use tiny_skia::Pixmap;
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        render::{ConnectionExt as _, Directformat, PictType},
        shape::{ConnectionExt as _, SK, SO},
        xproto::{
            self, ClipOrdering, ColormapAlloc, ConnectionExt as _, CreateGCAux, CreateWindowAux,
            ImageFormat, ImageOrder, Rectangle, VisualClass, Visualid, WindowClass,
        },
    },
    rust_connection::RustConnection,
};

use super::{super::advertised_gamescope_display, connect_overlay, tag_external_overlay};

const ARGB_DEPTH: u8 = 32;

pub(crate) struct FocusArrow {
    // X11 destroys the window and its resources when this connection closes.
    _connection: RustConnection,
}

impl FocusArrow {
    /// Draw at the advertised display's pixel size and place the returned art at bottom center.
    pub(crate) fn show(draw: fn(u32, u32) -> Pixmap) -> Result<Self, String> {
        Self::open(draw).map_err(|error| format!("Cannot show the Gamescope focus arrow: {error}"))
    }

    fn open(draw: fn(u32, u32) -> Pixmap) -> Result<Self, Box<dyn std::error::Error>> {
        let display = advertised_gamescope_display(|key| std::env::var_os(key))
            .ok_or("The Gamescope session did not advertise its root XWayland display.")?;
        let (conn, screen_index, gamescope) = connect_overlay(Some(&display))?;
        let screen = &conn.setup().roots[screen_index];
        let arrow = draw(
            screen.width_in_pixels.into(),
            screen.height_in_pixels.into(),
        );
        show(&conn, screen_index, gamescope, arrow, 0)?;
        Ok(Self { _connection: conn })
    }
}

pub(super) fn show(
    conn: &RustConnection,
    screen_index: usize,
    gamescope: bool,
    art: Pixmap,
    bottom: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    let screen = &conn.setup().roots[screen_index];
    let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);
    let (w, h) = (u16::try_from(art.width())?, u16::try_from(art.height())?);
    if w > width || u32::from(h) + u32::from(bottom) > u32::from(height) {
        return Err("The overlay is larger than the display.".into());
    }
    let x = i16::try_from((width - w) / 2)?;
    let y = i16::try_from(height - h - bottom)?;

    // Gamescope paints at the output origin. On plain X11 keep the window
    // tight to the opaque art so it needs no compositor.
    let (left, top, width, height, image_x, image_y) = if gamescope {
        (0, 0, width, height, x, y)
    } else {
        (x, y, w, h, 0, 0)
    };
    let visual = argb_visual(conn, screen_index)?;
    let background = conn.generate_id()?;
    conn.create_pixmap(ARGB_DEPTH, background, screen.root, width, height)?
        .check()?;
    paint_background(conn, background, width, height, image_x, image_y, art)?;

    let colormap = conn.generate_id()?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual)?
        .check()?;
    let window = conn.generate_id()?;
    conn.create_window(
        ARGB_DEPTH,
        window,
        screen.root,
        left,
        top,
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &CreateWindowAux::new()
            .background_pixmap(background)
            .border_pixel(0)
            .colormap(colormap)
            .override_redirect(1),
    )?
    .check()?;
    conn.free_pixmap(background)?.check()?;
    if gamescope {
        tag_external_overlay(conn, window)?;
    }
    conn.shape_rectangles(
        SO::SET,
        SK::INPUT,
        ClipOrdering::UNSORTED,
        window,
        0,
        0,
        &[],
    )?
    .check()?;
    conn.map_window(window)?.check()?;
    Ok(())
}

fn paint_background(
    conn: &RustConnection,
    background: xproto::Pixmap,
    width: u16,
    height: u16,
    x: i16,
    y: i16,
    art: Pixmap,
) -> Result<(), Box<dyn std::error::Error>> {
    let art_width = u16::try_from(art.width())?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, background, &CreateGCAux::new().foreground(0))?
        .check()?;
    conn.poly_fill_rectangle(
        background,
        gc,
        &[Rectangle {
            x: 0,
            y: 0,
            width,
            height,
        }],
    )?
    .check()?;

    let mut pixels = art.take();
    let byte_order = conn.setup().image_byte_order;
    for pixel in pixels.chunks_exact_mut(4) {
        match byte_order {
            ImageOrder::LSB_FIRST => pixel.swap(0, 2),
            ImageOrder::MSB_FIRST => pixel.rotate_right(1),
            _ => return Err("The X11 image byte order is unsupported.".into()),
        }
    }
    let stride = usize::from(art_width) * 4;
    // PutImage uses a 24-byte header plus 4 bytes for a BIG-REQUESTS length.
    let rows = conn.maximum_request_bytes().saturating_sub(28) / stride;
    if rows == 0 {
        return Err("The X11 request limit is too small for one overlay row.".into());
    }
    for (band, pixels) in pixels.chunks(rows * stride).enumerate() {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            background,
            gc,
            art_width,
            u16::try_from(pixels.len() / stride)?,
            x,
            i16::try_from(y as usize + band * rows)?,
            0,
            ARGB_DEPTH,
            pixels,
        )?
        .check()?;
    }
    conn.free_gc(gc)?.check()?;
    Ok(())
}

fn argb_visual(
    conn: &RustConnection,
    screen: usize,
) -> Result<Visualid, Box<dyn std::error::Error>> {
    let setup = conn.setup();
    let unsupported = "The display has no ARGB32 visual.";
    if !setup.pixmap_formats.iter().any(|format| {
        format.depth == ARGB_DEPTH && format.bits_per_pixel == 32 && format.scanline_pad == 32
    }) {
        return Err(unsupported.into());
    }
    let depth = setup.roots[screen]
        .allowed_depths
        .iter()
        .find(|depth| depth.depth == ARGB_DEPTH)
        .ok_or(unsupported)?;
    let formats = conn.render_query_pict_formats()?.reply()?;
    formats
        .screens
        .get(screen)
        .into_iter()
        .flat_map(|screen| &screen.depths)
        .filter(|depth| depth.depth == ARGB_DEPTH)
        .flat_map(|depth| &depth.visuals)
        .find(|visual| {
            depth.visuals.iter().any(|info| {
                info.visual_id == visual.visual && info.class == VisualClass::TRUE_COLOR
            }) && formats.formats.iter().any(|format| {
                format.id == visual.format
                    && format.type_ == PictType::DIRECT
                    && matches!(
                        format.direct,
                        Directformat {
                            red_shift: 16,
                            red_mask: 255,
                            green_shift: 8,
                            green_mask: 255,
                            blue_shift: 0,
                            blue_mask: 255,
                            alpha_shift: 24,
                            alpha_mask: 255,
                        }
                    )
            })
        })
        .map(|visual| visual.visual)
        .ok_or_else(|| unsupported.into())
}

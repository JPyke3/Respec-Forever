use tiny_skia::Pixmap;
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        render::{ConnectionExt as _, Directformat, PictType},
        shape::{ConnectionExt as _, SK, SO},
        xproto::{
            self, AtomEnum, ClipOrdering, ColormapAlloc, ConnectionExt as _, CreateGCAux,
            CreateWindowAux, EventMask, ImageFormat, ImageOrder, PropMode, Rectangle, VisualClass,
            Visualid, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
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
        debug_assert!(gamescope);
        show(&conn, screen_index, Target::External, |width, height| {
            Ok((draw(width.into(), height.into()), 0))
        })?;
        Ok(Self { _connection: conn })
    }
}

pub(super) enum Target {
    Desktop,
    External,
    Game(u32),
}

pub(super) fn show(
    conn: &RustConnection,
    screen_index: usize,
    target: Target,
    draw: impl FnOnce(u16, u16) -> Result<(Pixmap, u16), &'static str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let screen = &conn.setup().roots[screen_index];
    let bounds = match target {
        Target::Desktop => desktop_bounds(conn, screen),
        _ => None,
    }
    .unwrap_or(Rectangle {
        x: 0,
        y: 0,
        width: screen.width_in_pixels,
        height: screen.height_in_pixels,
    });
    let (width, height) = (bounds.width, bounds.height);
    let (art, bottom) = draw(width, height)?;
    let (w, h) = (u16::try_from(art.width())?, u16::try_from(art.height())?);
    if w > width || u32::from(h) + u32::from(bottom) > u32::from(height) {
        return Err("The overlay is larger than the display.".into());
    }
    let x = i16::try_from(i32::from(bounds.x) + i32::from((width - w) / 2))?;
    let y = i16::try_from(i32::from(bounds.y) + i32::from(height - h - bottom))?;

    // Only Gamescope's external plane paints at the output origin.
    let (left, top, width, height, image_x, image_y) = if matches!(target, Target::External) {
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
    match target {
        Target::External => tag_external_overlay(conn, window)?,
        Target::Game(app_id) => return map_caption(conn, window, app_id),
        Target::Desktop => {}
    }
    conn.map_window(window)?.check()?;
    Ok(())
}

fn desktop_bounds(conn: &RustConnection, screen: &xproto::Screen) -> Option<Rectangle> {
    use x11rb::protocol::randr::ConnectionExt as _;

    let visible = |x: i16, y: i16, width: u16, height: u16| {
        let right = (i32::from(x) + i32::from(width)).min(screen.width_in_pixels.into());
        let bottom = (i32::from(y) + i32::from(height)).min(screen.height_in_pixels.into());
        let (x, y) = (x.max(0), y.max(0));
        let width = right - i32::from(x);
        let height = bottom - i32::from(y);
        (width > 1 && height > 1).then_some(Rectangle {
            x,
            y,
            width: width as u16,
            height: height as u16,
        })
    };
    let focused = || {
        let window = conn.get_input_focus().ok()?.reply().ok()?.focus;
        if window <= u32::from(xproto::InputFocus::POINTER_ROOT) || window == screen.root {
            return None;
        }
        let geometry = conn.get_geometry(window).ok()?.reply().ok()?;
        let origin = conn
            .translate_coordinates(window, screen.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        if !origin.same_screen {
            return None;
        }
        visible(origin.dst_x, origin.dst_y, geometry.width, geometry.height)
    };
    focused().or_else(|| {
        let outputs = conn
            .randr_get_monitors(screen.root, true)
            .ok()?
            .reply()
            .ok()?;
        let primary = outputs.monitors.iter().find(|monitor| monitor.primary)?;
        visible(primary.x, primary.y, primary.width, primary.height)
    })
}

fn map_caption(
    conn: &RustConnection,
    window: u32,
    app_id: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let set = |name: &[u8], value| -> Result<(), x11rb::errors::ReplyError> {
        let atom = conn.intern_atom(false, name)?.reply()?.atom;
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atom,
            AtomEnum::CARDINAL,
            &[value],
        )?
        .check()
    };
    // Gamescope reads Wine's decoration style on PropertyNotify. Until it
    // subscribes, a visible override could take keyboard focus like a menu.
    set(b"_NET_WM_WINDOW_OPACITY", 0)?;
    set(b"GAMESCOPE_NO_FOCUS", 1)?;
    set(b"STEAM_GAME", app_id)?;
    conn.map_window(window)?.check()?;
    let start = std::time::Instant::now();
    while !conn
        .get_window_attributes(window)?
        .reply()?
        .all_event_masks
        .contains(EventMask::PROPERTY_CHANGE)
    {
        if start.elapsed() > std::time::Duration::from_millis(75) {
            return Err("Gamescope did not map the caption.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    const WS_EX_LAYERED: u32 = 0x80000;
    const WS_EX_TRANSPARENT: u32 = 0x20;
    set(b"_WINE_HWND_EXSTYLE", WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
    set(b"_NET_WM_WINDOW_OPACITY", u32::MAX)?;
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

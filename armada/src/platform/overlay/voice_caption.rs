use iced::advanced::graphics::text::{
    cosmic_text::{Attrs, Buffer, Color, Metrics, Shaping, SwashCache, Weight},
    font_system,
};
use tiny_skia::Pixmap;
use x11rb::{connection::Connection, rust_connection::RustConnection};

use super::{
    super::{GAME_X11_DISPLAY, advertised_gamescope_display},
    connect_overlay, gamescope_server_id,
    surface::{self, Target},
};

pub(crate) struct VoiceCaption {
    _connection: RustConnection,
}

impl VoiceCaption {
    pub(crate) fn show(words: &str) -> Result<Self, String> {
        Self::open(words).map_err(|error| format!("Cannot show the voice caption: {error}"))
    }

    fn open(words: &str) -> Result<Self, Box<dyn std::error::Error>> {
        // A caption belongs to the game's shortcut. The root display's one
        // external overlay slot may already be occupied by a HUD or companion.
        if let Some(id) = crate::launch::steam_shortcut()
            && let Ok((conn, index)) =
                x11rb::connect(std::env::var(GAME_X11_DISPLAY).ok().as_deref())
            && gamescope_server_id(&conn, conn.setup().roots[index].root)?.is_some()
            && let Ok(caption) = Self::present(words, conn, index, Target::Game(id))
        {
            return Ok(caption);
        }
        let display = advertised_gamescope_display(|key| std::env::var_os(key));
        let (conn, index, gamescope) = connect_overlay(display.as_deref())?;
        Self::present(
            words,
            conn,
            index,
            if gamescope {
                Target::External
            } else {
                Target::Desktop
            },
        )
    }

    fn present(
        words: &str,
        conn: RustConnection,
        index: usize,
        target: Target,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let screen = &conn.setup().roots[index];
        let height = screen.height_in_pixels;
        let art = draw(words, screen.width_in_pixels, height)?;
        surface::show(&conn, index, target, art, height / 4)?;
        Ok(Self { _connection: conn })
    }
}

fn draw(words: &str, width: u16, height: u16) -> Result<Pixmap, &'static str> {
    let size = (f32::from(height) / 27.).round().max(18.);
    let line_height = (size * 1.3).round();
    let limit = f32::from(width) * 0.7;
    let mut fonts = font_system()
        .write()
        .map_err(|_| "Cannot access the system fonts.")?;
    let fonts = fonts.raw();
    let mut buffer = Buffer::new_empty(Metrics::new(size, line_height));
    buffer.set_size(fonts, Some(limit), None);
    buffer.set_text(
        fonts,
        words.trim(),
        Attrs::new().weight(Weight::BOLD),
        Shaping::Advanced,
    );

    // Keep the last two shaped lines, including the unfinished word.
    let lines = buffer.layout_runs().collect::<Vec<_>>();
    let lines = &lines[lines.len().saturating_sub(2)..];
    let text_width = lines.iter().map(|line| line.line_w).fold(0., f32::max);
    if text_width == 0. {
        return Err("The caption has no visible text.");
    }
    let w = (text_width.min(limit) + size * 1.4).ceil() as u32;
    let h = (line_height * lines.len() as f32 + size * 0.6).ceil() as u32;
    let mut art = Pixmap::new(w, h).ok_or("Invalid caption size.")?;
    art.fill(tiny_skia::Color::from_rgba8(7, 17, 30, 255));
    let mut cache = SwashCache::new();
    for line in lines {
        let left = if line.rtl { limit - line.line_w } else { 0. };
        let x = (w as f32 - line.line_w) / 2. - left;
        let y = size * 0.3 + line.line_y - lines[0].line_top;
        for glyph in line.glyphs {
            let glyph = glyph.physical((x, y), 1.);
            cache.with_pixels(
                fonts,
                glyph.cache_key,
                Color::rgb(255, 255, 255),
                |dx, dy, color| {
                    let x = (glyph.x + dx) as u32;
                    let y = (glyph.y + dy) as u32;
                    if x >= w || y >= h {
                        return;
                    }
                    let offset = (y * w + x) as usize * 4;
                    let alpha = u16::from(color.a());
                    for (bg, fg) in art.data_mut()[offset..offset + 3]
                        .iter_mut()
                        .zip(color.as_rgba())
                    {
                        *bg =
                            ((u16::from(*bg) * (255 - alpha) + u16::from(fg) * alpha) / 255) as u8;
                    }
                },
            );
        }
    }
    Ok(art)
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::{
        shape::{ConnectionExt as _, SK},
        xproto::{ConnectionExt as _, CreateWindowAux, InputFocus, WindowClass},
    };

    #[test]
    fn caption_keeps_recent_unicode_lines() {
        let recent = "À gauche\nÜber die Brücke";
        let full = draw(&format!("Earlier words\n{recent}"), 1920, 1080).unwrap();
        let tail = draw(recent, 1920, 1080).unwrap();
        assert!(full.data() == tail.data());
        assert!(full.pixels().iter().any(|pixel| pixel.red() > 240));
        let long = draw(&"é".repeat(400), 1280, 720).unwrap();
        assert!(long.width() < 1280);
        assert!(long.height() < full.height());
    }

    #[test]
    #[ignore = "run on an isolated Xvfb display for a five-second capture"]
    fn live_voice_caption_on_x11() {
        let (conn, index) = x11rb::connect(None).unwrap();
        let screen = &conn.setup().roots[index];
        let (x, y) = (screen.width_in_pixels / 8, screen.height_in_pixels / 8);
        let (width, height) = (screen.width_in_pixels / 2, screen.height_in_pixels / 2);
        let frame = conn.generate_id().unwrap();
        let game = conn.generate_id().unwrap();
        for (window, parent, left, top) in [
            (frame, screen.root, x as i16, y as i16),
            (game, frame, 0, 0),
        ] {
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                parent,
                left,
                top,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )
            .unwrap()
            .check()
            .unwrap();
            conn.map_window(window).unwrap().check().unwrap();
        }
        conn.set_input_focus(InputFocus::PARENT, game, x11rb::CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
        let _caption = VoiceCaption::show("Wait for the healer before we pull").unwrap();
        let tree = conn.query_tree(screen.root).unwrap().reply().unwrap();
        let window = *tree.children.last().unwrap();
        let input = conn
            .shape_get_rectangles(window, SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        assert!(input.rectangles.is_empty());
        assert_eq!(conn.get_input_focus().unwrap().reply().unwrap().focus, game);
        let rect = conn.get_geometry(window).unwrap().reply().unwrap();
        assert!(rect.width < width);
        assert_eq!(rect.x as u16, x + (width - rect.width) / 2);
        assert_eq!(rect.y as u16 + rect.height, y + height - height / 4);
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

//! A picture in the terminal: two pixels to a character cell, the upper
//! half of the cell in one colour and the lower in another. It needs no
//! graphics protocol, so it works in any terminal and through tmux.

use std::path::Path;

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

pub fn is_picture(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
}

/// The picture scaled to fit `cols` by `rows` cells, with its size in
/// pixels. A small one is enlarged at most four times.
pub fn draw(path: &Path, cols: u16, rows: u16) -> Result<((u32, u32), Vec<Line<'static>>), String> {
    let picture = image::open(path).map_err(|e| format!("not shown: {e}"))?;
    let (w, h) = (picture.width().max(1), picture.height().max(1));
    let scale = (cols as f32 / w as f32).min(rows as f32 * 2.0 / h as f32).min(4.0);
    let (tw, th) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
    let small = picture.resize_exact(tw, th, image::imageops::FilterType::Triangle).to_rgba8();
    // a pixel that is mostly see-through is left as the terminal's own background
    let colour = |x: u32, y: u32| {
        let p = small.get_pixel_checked(x, y)?;
        (p[3] >= 128).then_some(Color::Rgb(p[0], p[1], p[2]))
    };
    let lines = (0..th.div_ceil(2))
        .map(|row| {
            Line::from(
                (0..tw)
                    .map(|x| match (colour(x, row * 2), colour(x, row * 2 + 1)) {
                        (Some(top), Some(bottom)) => Span::styled("▀", Style::default().fg(top).bg(bottom)),
                        (Some(top), None) => Span::styled("▀", Style::default().fg(top)),
                        (None, Some(bottom)) => Span::styled("▄", Style::default().fg(bottom)),
                        (None, None) => Span::raw(" "),
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    Ok(((w, h), lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_the_cells_two_pixels_to_a_row() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a.png");
        image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([x as u8, 0, 0, if x < 20 { 255 } else { 0 }]))
            .save(&path)
            .unwrap();
        assert!(is_picture(&path) && !is_picture(Path::new("a.rs")));
        let ((w, h), lines) = draw(&path, 20, 10).unwrap();
        assert_eq!((w, h, lines.len()), (40, 20, 5));
        assert_eq!(lines[0].spans.len(), 20);
        assert_eq!(lines[0].spans[0].content, "▀");
        assert_eq!(lines[0].spans[19].content, " ", "see-through stays empty");
    }
}

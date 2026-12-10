//! The tray's icon, drawn here rather than shipped as files: a hexagon, the cell of
//! Swarm's logo, filled while it works, an outline while it holds back, faint when the
//! agent is gone.

use crate::model::Look;

/// RGBA pixels of a `size`×`size` icon. On macOS the colour is ignored (a template image:
/// the menu bar draws it in its own colour); elsewhere it is the site's amber, or grey.
pub fn rgba(look: Look, size: u32) -> Vec<u8> {
    let (colour, alpha_scale) = match look {
        Look::Working => ([0xe0, 0xa0, 0x20], 1.0f32),
        Look::Holding => ([0x9a, 0x9a, 0x9a], 1.0),
        Look::Absent => ([0x9a, 0x9a, 0x9a], 0.45),
    };
    let filled = look == Look::Working;
    let s = size as f32;
    let (cx, cy) = (s / 2.0, s / 2.0);
    let r = s * 0.44;
    let stroke = (s * 0.11).max(1.5);
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            // Average of 4×4 samples per pixel: smooth edges.
            let mut cover = 0.0f32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
                    let d = hex_distance(px, py, r);
                    let inside = if filled {
                        d <= 0.0
                    } else {
                        d <= 0.0 && d > -stroke
                    };
                    if inside {
                        cover += 1.0 / 16.0;
                    }
                }
            }
            let i = ((y * size + x) * 4) as usize;
            out[i..i + 3].copy_from_slice(&colour);
            out[i + 3] = (cover * alpha_scale * 255.0).round() as u8;
        }
    }
    out
}

/// Signed distance from a point to a pointy-top hexagon of circumradius `r` (negative
/// inside).
fn hex_distance(x: f32, y: f32, r: f32) -> f32 {
    let (x, y) = (x.abs(), y.abs());
    let apothem = r * 3f32.sqrt() / 2.0;
    // The two edges that bound a pointy-top hexagon in the first quadrant.
    let side = x - apothem;
    let slanted = (x * 0.5 + y * 3f32.sqrt() / 2.0) - apothem;
    side.max(slanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque(px: &[u8]) -> usize {
        px.chunks_exact(4).filter(|p| p[3] > 128).count()
    }

    #[test]
    fn the_three_looks() {
        let size = 32;
        let working = rgba(Look::Working, size);
        let holding = rgba(Look::Holding, size);
        let absent = rgba(Look::Absent, size);
        assert_eq!(working.len(), 32 * 32 * 4);
        // A filled hexagon covers about two thirds of its square; an outline far less.
        let filled = opaque(&working);
        assert!((500..800).contains(&filled), "{filled}");
        let outline = opaque(&holding);
        assert!(outline > 100 && outline < filled / 2, "{outline}");
        // The centre is filled only while working.
        let centre = ((16 * 32 + 16) * 4 + 3) as usize;
        assert_eq!(working[centre], 255);
        assert_eq!(holding[centre], 0);
        // Absent is the outline, fainter.
        let max_alpha = |px: &[u8]| px.chunks_exact(4).map(|p| p[3]).max().unwrap();
        assert!(max_alpha(&absent) < 128 && max_alpha(&holding) == 255);
        // Corners stay transparent.
        assert_eq!(working[3], 0);
    }
}

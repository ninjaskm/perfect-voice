//! Procedural app icon: a blue rounded square with a white "V"
//! (voice). Generated in code so the window, tray and executable
//! share one mark without a binary asset pipeline. The same drawing
//! is exported as assets/perfect-voice.ico for the .exe resource.

/// RGBA pixels of the icon at `size` x `size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / s;
            let fy = y as f32 / s;
            // Rounded-square mask.
            let radius = 0.22;
            let dx = (fx - 0.5).abs() - (0.5 - radius);
            let dy = (fy - 0.5).abs() - (0.5 - radius);
            let outside =
                (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) > radius;
            if outside {
                continue;
            }
            // Blue gradient background.
            let t = (fx + fy) / 2.0;
            let mut r = (37.0 + 30.0 * t) as u8;
            let mut g = (99.0 + 40.0 * t) as u8;
            let mut b = (235.0 - 30.0 * t) as u8;
            // White V: two strokes meeting at the bottom center.
            let stroke = 0.09;
            let left = (fx - (0.28 + 0.22 * ((fy - 0.28) / 0.44).clamp(0.0, 1.0))).abs();
            let right = (fx - (0.72 - 0.22 * ((fy - 0.28) / 0.44).clamp(0.0, 1.0))).abs();
            let in_v = (0.28..=0.72).contains(&fy) && (left < stroke || right < stroke);
            // Small dot above the V, like a voice point.
            let dot = ((fx - 0.5).powi(2) + (fy - 0.18).powi(2)).sqrt() < 0.055;
            if in_v || dot {
                r = 255;
                g = 255;
                b = 255;
            }
            let index = ((y * size + x) * 4) as usize;
            pixels[index] = r;
            pixels[index + 1] = g;
            pixels[index + 2] = b;
            pixels[index + 3] = 255;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_expected_size_and_opaque_center() {
        let pixels = icon_rgba(64);
        assert_eq!(pixels.len(), 64 * 64 * 4);
        let center = ((32 * 64 + 32) * 4) as usize;
        assert_eq!(pixels[center + 3], 255);
        // Corners are transparent (rounded square).
        assert_eq!(pixels[3], 0);
    }
}

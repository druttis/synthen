use crate::screen::{BG, DIM, Screen, TEXT};
use std::f32::consts::PI;

// Clockwise from the lower left, with twelve o'clock at the midpoint.
const SWEEP: f32 = 1.5 * PI;

fn mark(s: &mut Screen, x: i32, y: i32, value: f32, radii: std::ops::RangeInclusive<i32>) {
    let (dx, dy) = ((value - 0.5) * SWEEP).sin_cos();
    for r in radii {
        let px = x + (r as f32 * dx).round() as i32;
        let py = y - (r as f32 * dy).round() as i32;
        s.dot(px, py, 1, TEXT);
    }
}

pub(super) fn knob(s: &mut Screen, x: i32, y: i32, fraction: f32, zero: Option<f32>, accent: u32) {
    let value = fraction.clamp(0., 1.);
    let origin = zero.unwrap_or(0.);
    let active = value.min(origin)..=value.max(origin);
    for dy in -21..=21 {
        for dx in -21i32..=21 {
            let r2 = dx * dx + dy * dy;
            if !(18 * 18..=21 * 21).contains(&r2) || dy > dx.abs() {
                continue;
            }
            let position = (dx as f32).atan2(-dy as f32) / SWEEP + 0.5;
            let color = if value != origin && active.contains(&position) {
                accent
            } else {
                0x405266
            };
            s.rect(x + dx, y + dy, 1, 1, color);
        }
    }
    if let Some(zero) = zero {
        mark(s, x, y, zero, 17..=22);
    }

    // A recessed lower edge and a one-pixel highlight on the cap.
    s.dot(x, y + 1, 16, BG);
    s.dot(x, y - 1, 15, 0x61758b);
    s.dot(x, y, 15, 0x26374a);
    s.dot(x, y - 1, 13, 0x354b61);
    mark(s, x, y, value, 4..=13);
}

pub(super) fn toggle(s: &mut Screen, x: i32, y: i32, on: bool, accent: u32) {
    for (r, color) in [(12, BG), (10, if on { accent } else { 0x405266 })] {
        s.rect(x - 15, y - r, 31, 2 * r + 1, color);
        s.dot(x - 15, y, r, color);
        s.dot(x + 15, y, r, color);
    }
    let cx = if on { x + 15 } else { x - 15 };
    s.dot(cx, y, 9, BG);
    s.dot(cx, y, 7, if on { TEXT } else { DIM });
}

// SPEC.md §72.1 – Val och layout
#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::GREEN;

    #[test]
    fn bipolar_arc_starts_at_zero_and_follows_the_pointer() {
        let mut s = Screen::new(vec![]);
        for value in [0., 0.5, 1.] {
            knob(&mut s, 32, 32, value, Some(0.5), GREEN);
            let pixel = |x: usize, y: usize| s.pixels[y * s.width + x];
            assert_eq!(pixel(32, 10), TEXT);
            assert_eq!(pixel(12, 32) == GREEN, value < 0.5);
            assert_eq!(pixel(52, 32) == GREEN, value > 0.5);
            assert_eq!(pixel(32, 21) == TEXT, value == 0.5);
        }
        knob(&mut s, 32, 32, 0.5, None, GREEN);
        assert_eq!(s.pixels[32 * s.width + 12], GREEN);
    }

    #[test]
    fn toggle_moves_the_thumb_and_lights_the_track() {
        let mut s = Screen::new(vec![]);
        for on in [false, true] {
            toggle(&mut s, 32, 32, on, GREEN);
            let row = &s.pixels[32 * s.width..];
            assert_eq!(row[17] == DIM, !on);
            assert_eq!(row[32] == GREEN, on);
            assert_eq!(row[47] == TEXT, on);
        }
    }
}

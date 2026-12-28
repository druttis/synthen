use crate::designer::{
    Designer, WIDTH,
    model::{Model, NodeMode},
};
use crate::screen::{BG, Screen};

const MAX_W: usize = 320;
const MAX_H: usize = 200;

pub(super) struct Thumbnail {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
}

impl Thumbnail {
    pub(super) fn new(model: &Model) -> Self {
        let mut d = Designer {
            model: model.clone(),
            ..Designer::default()
        };
        let node = &mut d.model.nodes[0];
        node.mode = NodeMode::Expanded;
        node.x = 0.;
        node.y = 0.;
        // Bound the scratch image even for code with thousands of outputs.
        // Render in local coordinates so extreme saved positions are harmless.
        let h = node.expanded_height();
        let zoom = (4096. / h).min(1.);
        d.viewport_view.offset = [8., 1.];
        d.viewport_view.zoom = zoom;
        let mut scratch = Screen::new(vec![]);
        let cw = (WIDTH * zoom).ceil() as usize + 16;
        let ch = (h * zoom).ceil() as usize + 2;
        scratch.resize(cw, ch);
        d.expanded_card(&mut scratch, 0);
        let scale = (MAX_W as f32 / cw as f32)
            .min(MAX_H as f32 / ch as f32)
            .min(1.);
        let width = ((cw as f32 * scale).round() as usize).max(1);
        let height = ((ch as f32 * scale).round() as usize).max(1);
        let mut pixels = vec![BG; width * height];
        for j in 0..height {
            let src = (2 * j + 1) * ch / (2 * height) * cw;
            for i in 0..width {
                pixels[j * width + i] = scratch.pixels[src + (2 * i + 1) * cw / (2 * width)];
            }
        }
        Self {
            pixels,
            width,
            height,
        }
    }

    pub(super) fn draw(&self, s: &mut Screen, x: i32, y: i32, w: i32, h: i32) {
        draw_pixels(s, &self.pixels, [self.width, self.height], [x, y, w, h]);
    }
}
pub(super) fn draw_art(
    s: &mut Screen,
    art: &crate::designer::model::Artwork,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    draw_pixels(s, art.pixels(), [art.width(), art.height()], [x, y, w, h]);
}
fn draw_pixels(s: &mut Screen, pixels: &[u32], [iw, ih]: [usize; 2], [x, y, w, h]: [i32; 4]) {
    if w <= 0 || h <= 0 {
        return;
    }
    let scale = (w as f64 / iw as f64).min(h as f64 / ih as f64);
    let width = ((iw as f64 * scale).round() as i64).max(1);
    let height = ((ih as f64 * scale).round() as i64).max(1);
    let x = x as i64 + (w as i64 - width) / 2;
    let y = y as i64 + (h as i64 - height) / 2;
    for j in y.max(0)..(y + height).min(s.height as i64) {
        let src = ((2 * (j - y) + 1) * ih as i64 / (2 * height)) as usize * iw;
        for i in x.max(0)..(x + width).min(s.width as i64) {
            let col = ((2 * (i - x) + 1) * iw as i64 / (2 * width)) as usize;
            s.pixels[j as usize * s.width + i as usize] = pixels[src + col];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::model::Unit;

    // SPEC.md §5 – Platt patchdesigner, Modulbibliotek och miniatyrbilder
    #[test]
    fn preview_shows_parameters_regardless_of_saved_position_and_mode() {
        let mut model = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        model.add(Unit::Oscillator, 0., 0.);
        let image = Thumbnail::new(&model);
        assert!(image.pixels.iter().any(|&p| p != BG));
        model.nodes[0].mode = NodeMode::Minimal;
        model.nodes[0].x = -f32::MAX;
        model.nodes[0].y = f32::MAX;
        assert_eq!(image.pixels, Thumbnail::new(&model).pixels);
        model.nodes[0].values[0] = 12. / 16.;
        assert_ne!(image.pixels, Thumbnail::new(&model).pixels);
    }

    // SPEC.md §5 – Redigering av kodnoder, Modulbibliotek och miniatyrbilder
    #[test]
    fn many_named_outputs_fit_in_a_bounded_preview() {
        let mut model = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        model.add(Unit::Code, 0., 0.);
        for count in [25, 512] {
            let source: String = (0..count).map(|i| format!("out ch{i};")).collect();
            model.set_code(0, &source).unwrap();
            let image = Thumbnail::new(&model);
            assert!(image.width <= MAX_W && image.height <= MAX_H);
            let mut s = Screen::new(vec![]);
            image.draw(&mut s, -5, 0, 320, 200);
            assert!(s.pixels.iter().any(|&p| p != BG));
        }
    }
}

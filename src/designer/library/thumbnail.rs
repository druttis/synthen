use crate::designer::{Designer, ROW, WIDTH, model::Model};
use crate::screen::{BG, Screen, W};

const MAX_W: usize = 320;
const MAX_H: usize = 200;

pub(super) struct Thumbnail {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
}

impl Thumbnail {
    pub(super) fn new(model: &Model) -> Self {
        let scope = (!model.groups.is_empty()).then_some(0);
        let mut d = Designer {
            model: model.clone(),
            panel: true,
            example: true,
            scope,
            ..Designer::default()
        };
        d.views[1].offset = [0., 0.];
        // Match the editor's stacking order: module panels, then exposed controls.
        let mut cards = vec![];
        for (id, node) in model.nodes.iter().enumerate() {
            if d.visible(id) {
                cards.push((id, None, d.pos(id), 60. + ROW * node.values.len() as f32));
            }
        }
        for (id, node) in model.nodes.iter().enumerate() {
            if d.panel_member(id) {
                for &control in &node.layout(scope).controls {
                    cards.push((id, Some(control), control.pos, control.kind.height()));
                }
            }
        }
        if cards.is_empty() {
            return Self {
                pixels: vec![BG],
                width: 1,
                height: 1,
            };
        }

        // Measure offsets from the minimum before adding card dimensions. Even
        // widely separated f32 positions then need only a fixed-size raster.
        let mut left = f64::INFINITY;
        let mut top = f64::INFINITY;
        for &(_, _, [x, y], _) in &cards {
            left = left.min(x as f64);
            top = top.min(y as f64);
        }
        let mut width = 0f64;
        let mut height = 0f64;
        for &(_, _, [x, y], h) in &cards {
            width = width.max(x as f64 - left + WIDTH as f64 + 2.);
            height = height.max(y as f64 - top + h as f64 + 2.);
        }
        let scale = (MAX_W as f64 / width).min(MAX_H as f64 / height).min(1.);
        let width = ((width * scale).round() as usize).max(1);
        let height = ((height * scale).round() as usize).max(1);
        let mut pixels = vec![BG; width * height];
        let mut scratch = Screen::new(vec![]);
        for (id, mut control, [x, y], h) in cards {
            // Render at local origin, independent of world coordinate precision.
            if let Some(c) = &mut control {
                c.pos = [1., 1.];
            } else {
                d.model.nodes[id].layout_mut(scope).panel = Some([1., 1.]);
            }
            d.card(&mut scratch, id, control.as_ref());
            let cw = WIDTH as usize + 2;
            let ch = h as usize + 2;
            let w = ((cw as f64 * scale).round() as usize).clamp(1, width);
            let h = ((ch as f64 * scale).round() as usize).clamp(1, height);
            let x = (((x as f64 - left) * scale).round() as usize).min(width - w);
            let y = (((y as f64 - top) * scale).round() as usize).min(height - h);
            for j in 0..h {
                let src = (2 * j + 1) * ch / (2 * h) * W;
                let dst = (y + j) * width + x;
                for i in 0..w {
                    pixels[dst + i] = scratch.pixels[src + (2 * i + 1) * cw / (2 * w)];
                }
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
    use crate::designer::model::{Control, ControlKind};

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn preview_uses_module_panel_and_its_exposed_controls() {
        let mut model = Model::default();
        let group = model.group(&[0, 1], &[]).unwrap();
        let mut module = model.module(group).unwrap();
        for n in &mut module.nodes {
            n.layout_mut(Some(0)).panel_hidden = true;
        }
        let blank = Thumbnail::new(&module);
        assert!(blank.pixels.iter().all(|&p| p == BG));
        module.nodes[0].layout_mut(Some(0)).controls.push(Control {
            input: 0,
            pos: [-535., -104.],
            kind: ControlKind::Slider,
        });
        let image = Thumbnail::new(&module);
        assert!(image.pixels.iter().any(|&p| p != BG));
        module.nodes[0].values[0] = 12.;
        assert_ne!(image.pixels, Thumbnail::new(&module).pixels);
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn negative_coordinates_and_distant_cards_fit_in_a_bounded_preview() {
        let mut model = Model::default();
        model.nodes[0].layout_mut(None).panel = Some([-f32::MAX, 0.]);
        model.nodes[1].layout_mut(None).panel = Some([f32::MAX, 0.]);
        let image = Thumbnail::new(&model);
        assert!(image.pixels.len() <= MAX_W * MAX_H);
        assert_ne!(image.pixels[0], BG);
        assert_ne!(image.pixels[image.width - 1], BG);
        let mut s = Screen::new(vec![]);
        image.draw(&mut s, -5, 0, 320, 200);
        assert!(s.pixels.iter().any(|&p| p != BG));
    }
}

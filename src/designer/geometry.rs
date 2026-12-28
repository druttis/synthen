use super::*;
use model::NodeMode;

#[derive(Clone, Copy)]
pub(super) struct Canvas {
    pub width: f32,
    pub bottom: f32,
    scale: Point,
    offset: Point,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            width: crate::screen::W as f32,
            bottom: crate::screen::H as f32 - 208.,
            scale: [1.; 2],
            offset: [0.; 2],
        }
    }
}

impl Canvas {
    pub fn logical(self, [x, y]: Point) -> Point {
        [
            (x - self.offset[0]) * self.scale[0],
            (y - self.offset[1]) * self.scale[1],
        ]
    }
}

impl Designer {
    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.left = false;
        self.right = false;
    }

    pub fn viewport(&mut self, width: usize, height: usize, scale: Point, offset: Point) {
        self.canvas = Canvas {
            width: width as f32,
            bottom: height as f32 - 208.,
            scale,
            offset,
        };
        self.library.resize([self.canvas.width, self.canvas.bottom]);
        self.refresh_panel();
    }

    pub(super) fn mode(&self, id: usize) -> NodeMode {
        self.model.nodes[id].mode
    }

    pub(super) fn node_contains(&self, id: usize, [x, y]: Point) -> bool {
        let mode = self.mode(id);
        let [a, b] = self.pos(id);
        (a..a + mode.width()).contains(&x)
            && (b..b + mode.height(&self.model.nodes[id])).contains(&y)
    }
}

impl model::Node {
    pub(super) fn row_height(&self) -> f32 {
        if matches!(self.unit, model::Unit::Envelope | model::Unit::Oscillator) {
            26.
        } else {
            ROW
        }
    }

    pub(super) fn expanded_height(&self) -> f32 {
        let padding = if matches!(self.unit, model::Unit::Envelope | model::Unit::Oscillator) {
            44.
        } else {
            60.
        };
        padding + self.row_height() * self.values.len() as f32 + self.output_rows() as f32 * 26.
    }

    fn output_rows(&self) -> usize {
        match self.output_count() {
            0 | 1 => 0,
            count => count,
        }
    }

    pub(super) fn selector_len(&self, input: usize) -> Option<usize> {
        if let Some(control) = &self.inputs()[input].control {
            return match &control.kind {
                synthen::dsp::ControlKind::Choices(options) => Some(options.len()),
                _ => None,
            };
        }
        self.factory_selector(input).map(<[_]>::len)
    }

    pub(super) fn factory_selector(&self, input: usize) -> Option<&'static [&'static str]> {
        match (self.unit, self.inputs()[input].name.as_ref()) {
            (model::Unit::Oscillator, "wave") => Some(&["Sine", "Saw"]),
            (model::Unit::Filter, "mode") => Some(&["LP", "HP", "BP", "NOTCH"]),
            _ => None,
        }
    }

    pub(super) fn control_value(&self, input: usize, value: f32) -> f32 {
        if let Some(control) = &self.inputs()[input].control {
            return control.quantize(value);
        }
        if (self.unit == model::Unit::Oscillator && self.inputs()[input].name == "semitones")
            || (self.factory_selector(input).is_some() && !self.connectable(input))
        {
            value.round()
        } else {
            value
        }
    }

    fn port_count(&self, end: usize) -> usize {
        (0..end).filter(|&i| self.connectable(i)).count()
    }
}

impl NodeMode {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Expanded => Self::Compact,
            Self::Compact => Self::Minimal,
            Self::Minimal => Self::Expanded,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Expanded => "EXPANDED",
            Self::Compact => "COMPACT",
            Self::Minimal => "MINIMAL",
        }
    }
    pub(super) fn width(self) -> f32 {
        match self {
            Self::Expanded => WIDTH,
            Self::Compact => 164.,
            Self::Minimal => 92.,
        }
    }
    pub(super) fn height(self, node: &model::Node) -> f32 {
        let n = node.port_count(node.values.len()) + node.output_rows();
        match self {
            Self::Expanded => node.expanded_height(),
            Self::Compact => 32. + 26. * n as f32,
            Self::Minimal => 8. + 26. * n.max(1) as f32,
        }
    }
    pub(super) fn input_y(self, node: &model::Node, i: usize) -> f32 {
        match self {
            Self::Expanded => 36. + node.row_height() * (i as f32 + 0.5),
            Self::Compact => 43. + 26. * node.port_count(i) as f32,
            Self::Minimal => 17. + 26. * node.port_count(i) as f32,
        }
    }
    pub(super) fn output_y(self, node: &model::Node, i: usize) -> f32 {
        if node.output_rows() > 0 {
            let start = match self {
                Self::Expanded => 36. + node.row_height() * node.values.len() as f32,
                Self::Compact => 30. + 26. * node.port_count(node.values.len()) as f32,
                Self::Minimal => 4. + 26. * node.port_count(node.values.len()) as f32,
            };
            return start + 13. + 26. * i as f32;
        }
        match self {
            Self::Expanded => 20.,
            Self::Compact => 15.,
            Self::Minimal => 17.,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keyboard::Keyboard, screen::Screen};
    use NodeMode::*;

    // SPEC.md §10 – Voice och Global, §5 – Oscillator och kompakt ADSR
    #[test]
    fn global_osc_scope_and_mode_changes_are_atomic() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let title = [88., 22.];
        let original = d.model.clone();
        d.patch_context(title, false, &bus, 48000).unwrap();
        assert_eq!(d.model, original);
        let reason = d.patch_context(title, true, &bus, 48000).unwrap_err();
        assert!(reason.contains("#1") && reason.contains("Hz"));
        assert_eq!(d.model, original);
        d.set_value(0, 8, 1., &bus).unwrap();
        d.patch_context(title, true, &bus, 48000).unwrap();
        for expected in [2., 1.] {
            let [x, y] = d.input(0, 8);
            d.mouse = d.view().screen([x + 80., y]);
            d.press(&bus, 48000, &mut Keyboard::default()).unwrap();
            assert_eq!(d.model.nodes[0].values[8], expected);
        }
        let before = d.model.clone();
        assert!(d.set_value(0, 8, 0., &bus).is_err());
        d.drag = Some(Drag::Cable((1, 0)));
        d.mouse = d.view().screen(d.input(0, 3));
        let reason = d.release_drag(&bus, 48000).unwrap_err();
        assert!(reason.contains("#2") && reason.contains("#1"));
        assert_eq!(d.model, before);
        for mode in [Compact, Minimal, Expanded] {
            d.model.set_mode(0, mode);
            d.draw(&mut Screen::new(vec![0.; 640]));
            d.patch_context(title, true, &bus, 48000).unwrap();
            assert!(!d.model.nodes[0].global);
            d.patch_context(title, true, &bus, 48000).unwrap();
            assert!(d.model.nodes[0].global);
        }
    }

    // SPEC.md §10 – Kompilering och verifiering, Voice och Global
    #[test]
    fn rejected_voice_to_global_cable_keeps_the_playing_graph_in_phase() {
        let mut d = Designer::default();
        d.model.nodes[0].values[8] = 1.;
        d.model.nodes[0].global = true;
        let bus = Bus::new();
        let reference = Bus::new();
        let mut playing = d.model.build(48000).unwrap();
        let mut uninterrupted = d.model.build(48000).unwrap();
        for b in [&bus, &reference] {
            b.send(synthen::live::Event::On {
                key: 1,
                note: 49,
                velocity: 100,
            });
        }
        for block in 0..3 {
            if block == 1 {
                d.drag = Some(Drag::Cable((1, 0)));
                d.mouse = d.view().screen(d.input(0, 3));
                assert!(d.release_drag(&bus, 48000).is_err());
            }
            let mut actual = [0f32; 512];
            let mut expected = [0f32; 512];
            bus.render(&mut playing, &mut actual, 2);
            reference.render(&mut uninterrupted, &mut expected, 2);
            assert!(expected.iter().any(|v| v.abs() > 0.001));
            assert_eq!(actual, expected, "block {block}");
        }
    }

    // SPEC.md §10 – Voice och Global, §5 – Redigering av kodnoder
    #[test]
    fn global_osc_starts_once_even_after_apply_and_rename() {
        let mut m = Model::default();
        let osc = &mut m.nodes[0];
        osc.global = true;
        osc.values[2] = 1.;
        osc.values[8] = 1.;
        osc.values[13] = 0.25;
        let code = osc.source();
        m.set_code(0, &code).unwrap();
        m.set_code(0, &synthen::dsp::with_label(&code, "Sweep").unwrap())
            .unwrap();
        let mut voice = m.build_lanes(48000, 1).unwrap().pop().unwrap();
        let mut frame = synthen::vm::Frame::default();
        for i in 1..=4 {
            frame.gate = i > 1;
            frame.trigger = i == 2 || i == 4;
            voice.process(&mut frame);
            let expected = -0.5 + 2. * i as f32 * 4. / 48000.;
            assert!((voice.output(0, "value").unwrap() - expected).abs() < 1e-6);
        }
    }

    // SPEC.md §5 – Stereonoder för effect lanes, §8 – Verifieringsfall för första prototypen
    #[test]
    fn drag_stereo_outputs_independently_in_each_display_mode() {
        for mode in [Expanded, Compact, Minimal] {
            let bus = Bus::new();
            let mut d = Designer::default();
            let mut keys = Keyboard::default();
            d.model.nodes.clear();
            d.model.wires.clear();
            let source = d.model.add(model::Unit::AudioInput, 48., 56.);
            let sink = d.model.add(model::Unit::AudioOutput, 420., 56.);
            d.model.set_mode(source, mode);
            d.model.set_mode(sink, mode);
            for channel in 0..2 {
                d.mouse = d.view().screen(d.output(source, channel));
                d.press(&bus, 48000, &mut keys).unwrap();
                d.mouse = d.view().screen(d.input(sink, 1 - channel));
                d.release_drag(&bus, 48000).unwrap();
            }
            assert_eq!(d.model.wires.len(), 2);
            let mut voice = d.model.build_lanes(48000, 1).unwrap().pop().unwrap();
            let mut frame = synthen::vm::Frame {
                audio: [0.25, -0.5],
                ..Default::default()
            };
            assert_eq!(voice.process(&mut frame).audio, [-0.5, 0.25]);
        }
    }

    // SPEC.md §6 – Modulationsingångar med modin, §8 – Verifieringsfall för första prototypen
    #[test]
    fn modulation_slider_stays_live_while_wired_and_keeps_depth_on_disconnect() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.model.nodes.clear();
        d.model.wires.clear();
        let source = d.model.add(model::Unit::Code, 40., 45.);
        d.model
            .set_code(source, "out a; out b; a=0.75; b=-0.25;")
            .unwrap();
        let id = d.model.add(model::Unit::Code, 320., 45.);
        d.model
            .set_code(
                id,
                r#"in direct; modin fm "Freq Mod" = 0.5;
            audioout l,r; l=0.5+fm; r=direct;"#,
            )
            .unwrap();
        assert_eq!(d.model.nodes[id].inputs()[1].label(), "Freq Mod");
        assert!(d.model.connect(source, id, 0));
        for output in 0..2 {
            assert!(d.model.connect_output(source, output, id, 1));
        }
        let mut pool = d.model.build(48000).unwrap();
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        let mut frame = [0f32; 2];
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, [0.75, 0.75]);

        for input in 0..2 {
            let [x, y] = d.input(id, input);
            d.mouse = d.view().screen([x + 14. + (WIDTH - 28.) * 0.25, y]);
            d.press(&bus, 48000, &mut Keyboard::default()).unwrap();
            d.release_drag(&bus, 48000).unwrap();
        }
        assert_eq!(d.model.nodes[id].values, [0., -0.5]);
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, [0.25, 0.75]);

        d.model
            .set_code(
                id,
                r#"modin fm "Freq Mod" = 0.5; in direct;
            audioout l,r; l=0.5+fm; r=direct;"#,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("modulation.json");
        d.model.save(&path).unwrap();
        let mut model = Model::load(&path).unwrap();
        assert_eq!(model.nodes[id].values, [-0.5, 0.]);
        for expected in [0.25, 0.5] {
            let mut voice = model.build_lanes(48000, 1).unwrap().pop().unwrap();
            let patch = model.build_stack(48000).unwrap();
            let mut input = synthen::vm::Frame::default();
            assert_eq!(voice.process(&mut input).audio, [expected, 0.75]);
            assert_eq!(patch.voice().process(&mut input), [expected, 0.75]);
            model.wires.retain(|w| w.input != 0);
        }
        assert_eq!(model.nodes[id].values[0], -0.5);
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – Modulationsingångar med modin
    #[test]
    fn modulation_counts_as_one_cable_and_one_control_on_an_edited_factory_node() {
        let mut d = Designer::default();
        let id = d.model.add(model::Unit::Oscillator, 320., 45.);
        let source = r#"modin wave "Wave Mod"; in a; in b; in c; in d; in e;"#;
        d.model
            .set_code(id, &format!("{source} param depth;"))
            .unwrap();
        let node = &d.model.nodes[id];
        assert_eq!(node.selector_len(0), None);
        assert_eq!(node.inputs()[0].label(), "Wave Mod");
        assert_eq!(node.values[0], 0.);
        assert!(node.connectable(0));
        assert!(!node.connectable(6));
        assert!(d.model.set_code(id, &format!("{source} in f;")).is_err());
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – DSP-språk, §7 – Normaliserade parametrar
    #[test]
    fn sixteenth_row_accepts_modulation_and_survives_reload() {
        let mut d = Designer::default();
        d.viewport(1280, 900, [1.; 2], [0.; 2]);
        d.model.nodes.clear();
        d.model.wires.clear();
        let source = d.model.add(model::Unit::Code, 40., 45.);
        d.model.set_code(source, "out x; x=0.5;").unwrap();
        let id = d.model.add(model::Unit::Code, 320., 45.);
        let controls = (0..10).map(|i| format!("param p{i};")).collect::<String>();
        let code = format!(
            "{controls} in a; in b; in c; in d; in e; modin depth; audioout l,r; l=depth; r=p9;"
        );
        d.model.set_code(id, &code).unwrap();
        assert!(d.model.connect(source, id, 15));
        let before = d.model.clone();
        assert!(
            d.model
                .set_code(id, &format!("param extra; {code}"))
                .is_err()
        );
        assert_eq!(d.model, before);
        for mode in [Compact, Minimal, Expanded] {
            d.model.set_mode(id, mode);
            assert_eq!(d.hit_input(d.input(id, 15)), Some((id, 15)));
        }
        let bus = Bus::new();
        for i in [9, 15] {
            let [x, y] = d.input(id, i);
            d.mouse = d.view().screen([x + 14. + (WIDTH - 28.) * 0.25, y]);
            d.press(&bus, 48000, &mut Keyboard::default()).unwrap();
            d.release_drag(&bus, 48000).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("controls.json");
        d.model.save(&path).unwrap();
        let model = Model::load(&path).unwrap();
        assert_eq!(model.nodes[id].values.len(), 16);
        let mut voice = model.build_lanes(48000, 1).unwrap().pop().unwrap();
        let patch = model.build_stack(48000).unwrap();
        let fixed = model.build_fixed_stack(48000).unwrap();
        let mut frame = synthen::vm::Frame::default();
        assert_eq!(voice.process(&mut frame).audio, [-0.25, -0.5]);
        assert_eq!(patch.voice().process(&mut frame), [-0.25, -0.5]);
        assert_eq!(fixed.voice().process(&mut frame), [-0.25, -0.5]);
    }

    // SPEC.md §7 – Normaliserade parametrar, Förhandslyssning och redigering
    #[test]
    fn declared_controls_show_labels_and_round_trip_dsp_values() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let id = d.model.add(model::Unit::Code, 320., 45.);
        d.model
            .set_code(
                id,
                r#"
            param type "Filter" ["LP", "BP", "HP", "NOTCH"];
            nparam gain "Level" [0, 2] = 1;
            nparam detune "Cents" [-100, 100];
            param pitch "Semitones" [-48, 48];
            param only "Single" ["Only"];
        "#,
            )
            .unwrap();
        let node = &d.model.nodes[id];
        assert_eq!(node.values, [0., 0.5, 0., 0., 0.]);
        let inputs = node.inputs();
        assert_eq!(inputs[0].label(), "Filter");
        assert_eq!(inputs[1].label(), "Level");
        assert_eq!(
            inputs[1].control.as_ref().unwrap().display(node.values[1]),
            "1"
        );
        assert!(inputs.iter().enumerate().all(|(i, _)| !node.connectable(i)));
        let [x, y] = d.input(id, 0);
        d.mouse = d.view().screen([x + 80., y]);
        d.press(&bus, 48000, &mut Keyboard::default()).unwrap();
        let node = &d.model.nodes[id];
        assert_eq!(
            node.inputs()[0]
                .control
                .as_ref()
                .unwrap()
                .display(node.values[0]),
            "BP"
        );
        d.parameter(id, 1, WIDTH - 14., &bus).unwrap();
        d.parameter(id, 2, WIDTH / 2., &bus).unwrap();
        assert_eq!(d.model.nodes[id].values[2], 0.);
        d.set_value(id, 2, -0.5 / 128., &bus).unwrap();
        d.set_value(id, 3, 5.5, &bus).unwrap();
        assert_eq!(
            d.model.nodes[id].values,
            [1., 127. / 128., -1. / 128., 6., 0.]
        );
        d.draw(&mut Screen::new(vec![0.; 640]));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("controls.json");
        d.model.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), d.model);
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR, Moduler
    #[test]
    fn wave_click_toggles_without_a_cable_and_adsr_sliders_have_no_sockets() {
        let mut d = Designer::default();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        let osc = d
            .model
            .nodes
            .iter()
            .position(|n| n.unit == model::Unit::Oscillator)
            .unwrap();
        let env = d
            .model
            .nodes
            .iter()
            .position(|n| n.unit == model::Unit::Envelope)
            .unwrap();
        assert_eq!(d.model.nodes[osc].values[2], 0.);
        let [x, y] = d.input(osc, 2);
        d.mouse = d.view().screen([x + 30., y]);
        for expected in [1., 2., 3., 4., 5., 6., 0.] {
            d.press(&bus, 48000, &mut keys).unwrap();
            assert_eq!(d.model.nodes[osc].values[2], expected);
            assert!(d.drag.is_none());
        }
        assert_eq!(d.hit_input([x, y]), None);
        assert!(!d.model.connect(env, osc, 2));
        for (i, name) in ["attack", "decay", "sustain", "release"].iter().enumerate() {
            let [x, y] = d.input(env, i);
            assert_eq!(d.hit_input([x, y]), None);
            assert_eq!(d.model.nodes[env].inputs()[i].name, *name);
            d.mouse = d.view().screen([x + WIDTH - 14., y]);
            d.press(&bus, 48000, &mut keys).unwrap();
            assert_eq!(
                d.model.nodes[env].values[i],
                d.model.nodes[env].inputs()[i].max
            );
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR, Noder i schemat
    #[test]
    fn oscillator_and_filter_selectors_follow_port_names_and_factory_nodes_open_in_edit() {
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        for unit in model::factory_units() {
            let mut d = Designer::default();
            let id = d.model.add(unit, 320., 45.);
            d.mouse = d.view().screen([420., 60.]);
            d.press(&bus, 48000, &mut keys).unwrap();
            let code = d.draft.as_ref().unwrap();
            assert_eq!(code.id, Some(id));
            assert_eq!(code.source(), d.model.nodes[id].source());
        }
        let mut d = Designer::default();
        let id = d.model.add(model::Unit::Filter, 320., 45.);
        d.model
            .set_code(id, "param mode; in signal; out value; value = signal;")
            .unwrap();
        let [x, y] = d.input(id, 0);
        assert_eq!(d.hit_input([x, y]), None);
        d.mouse = d.view().screen([x + 100., y]);
        for mode in [1., 2., 3., 0.] {
            d.press(&bus, 48000, &mut keys).unwrap();
            assert_eq!(d.model.nodes[id].values[0], mode);
        }
        for mode in [Expanded, Compact, Minimal] {
            d.model.set_mode(0, mode);
            let [x, y] = d.input(0, 0);
            let sockets = (0..mode.height(&d.model.nodes[0]) as usize)
                .filter_map(|dy| d.hit_input([x, y + dy as f32]))
                .filter(|&(node, _)| node == 0)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(sockets.len(), 3);
            for i in [3, 7, 12] {
                assert_eq!(d.hit_input(d.input(0, i)), Some((0, i)));
            }
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn oscillator_semitones_are_whole() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        let [x, y] = d.input(0, 4);
        d.mouse = d.view().screen([x + 103., y]);
        d.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(d.model.nodes[0].values[4], 1.);
    }

    // SPEC.md §5 – Noder i schemat
    #[test]
    fn changing_mode_preserves_audio_connections() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        let mut pool = d.model.build(48000).unwrap();
        let mut reference = d.model.build(48000).unwrap();
        let on = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        bus.send(on);
        reference.event(on);
        let original = d.model.clone();
        let mut screen = Screen::new(vec![0.; 640]);
        d.selected = Some(2);
        for mode in [Compact, Minimal, Expanded] {
            d.mouse = [545., 46.];
            d.press(&bus, 48000, &mut keys).unwrap();
            assert_eq!(d.mode(2), mode);
            d.draw(&mut screen);
            for (i, wire) in original.wires.iter().take(2).enumerate() {
                let p = d.input(2, i);
                assert_eq!(d.hit_input(p), Some((2, i)));
                assert_eq!(d.input(wire.to, wire.input), p);
            }
            d.mouse = d.view().screen(d.output(2, 0));
            d.press(&bus, 48000, &mut keys).unwrap();
            assert!(matches!(d.drag, Some(Drag::Cable((2, 0)))));
            d.cancel_drag();
            assert_eq!(d.model.wires, original.wires);
            assert_eq!(d.model.nodes[2].values, original.nodes[2].values);
            let mut frames = [0f32; 128];
            bus.render(&mut pool, &mut frames, 2);
            for &pair in frames.as_chunks::<2>().0 {
                assert_eq!(pair, reference.sample());
            }
            d.selected = Some(2);
        }
        assert_eq!(d.model, original);
    }

    // SPEC.md §5 – Noder i schemat
    #[test]
    fn node_modes_round_trip_and_old_nodes_expand() {
        let mut m = Model::default();
        m.set_mode(0, Minimal);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("modes.json");
        m.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), m);
        let mut json = serde_json::to_value(&m).unwrap();
        for n in json["nodes"].as_array_mut().unwrap() {
            n.as_object_mut().unwrap().remove("mode");
        }
        let old: Model = serde_json::from_value(json).unwrap();
        assert!(old.nodes.iter().all(|n| n.mode == Expanded));
    }

    // SPEC.md §5 – Fönster och arbetsyta, Noder i schemat
    #[test]
    fn added_canvas_area_accepts_nodes_at_native_zoom() {
        let mut d = Designer::default();
        let mut s = Screen::new(vec![0.; 640]);
        d.viewport(1600, 1000, [1.; 2], [0.; 2]);
        s.resize(1600, 1000);
        d.model.nodes[2].x = 1120.;
        d.model.nodes[2].y = 550.;
        d.model.set_mode(2, Compact);
        d.draw(&mut s);
        let p = d.view().screen(d.input(2, 1));
        assert!(p[0] > 1120. && p[1] > 482.);
        assert_ne!(
            s.pixels[p[1] as usize * s.width + p[0] as usize],
            crate::screen::BG
        );
        d.mouse = [p[0] + 30., p[1]];
        d.press(&Bus::new(), 48000, &mut Keyboard::default())
            .unwrap();
        assert_eq!(d.selected, Some(2));
        assert!(matches!(d.drag, Some(Drag::Move(2, _))));
        let before = d.model.clone();
        d.viewport(1120, 690, [2., 2.], [20., 15.]);
        assert_eq!(d.canvas.logical([320., 180.]), [600., 330.]);
        assert_eq!(d.view().zoom, 1.);
        assert_eq!(d.model, before);
    }
}

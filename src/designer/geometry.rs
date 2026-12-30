use super::*;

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
        self.last_node_click = None;
        for dialog in &mut self.dialogs {
            dialog.cancel_drag();
        }
        // If focus returns with the button still down, the dialog must
        // see a release before a fresh press can start another gesture.
        self.left = !self.dialogs.is_empty();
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

    pub(super) fn node_contains(&self, id: usize, [x, y]: Point) -> bool {
        let [a, b] = self.pos(id);
        (a..a + COMPACT_WIDTH).contains(&x)
            && (b..b + self.model.nodes[id].compact_height()).contains(&y)
    }
}

impl model::Node {
    pub(super) fn row_height(&self) -> f32 {
        ROW
    }

    pub(super) fn expanded_height(&self) -> f32 {
        let padding = 60.;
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
        self.inputs()[input].legacy_choices().map(<[_]>::len)
    }

    fn port_count(&self, end: usize) -> usize {
        (0..end).filter(|&i| self.connectable(i)).count()
    }

    pub(super) fn compact_height(&self) -> f32 {
        32. + 26. * (self.port_count(self.values.len()) + self.output_rows()) as f32
    }

    pub(super) fn input_y(&self, i: usize) -> f32 {
        43. + 26. * self.port_count(i) as f32
    }

    pub(super) fn output_y(&self, i: usize) -> f32 {
        if self.output_rows() == 0 {
            15.
        } else {
            43. + 26. * (self.port_count(self.values.len()) + i) as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keyboard::Keyboard, screen::Screen};
    use model::NodeMode::*;

    // SPEC.md §70.2 – Deklarativ presentation
    #[test]
    fn extreme_float_controls_keep_distinct_endpoints() {
        let mut m = Model::default();
        let id = m.add(model::Unit::Code, 0., 0.);
        m.set_code(id,r#"param wide "Wide" [float -3e38, 3e38]; param close "Close" [float 16384, 16384.002] [log];"#).unwrap();
        let inputs = m.nodes[id].inputs();
        for p in inputs {
            assert_eq!(p.fraction(p.min), 0.);
            assert_eq!(p.fraction(p.max), 1.);
            assert_eq!(p.slider_value(0.), p.min);
            assert_eq!(p.slider_value(1.), p.max);
        }
        assert_eq!(inputs[0].fraction(0.), 0.5);
        assert_eq!(inputs[0].slider_value(0.5), 0.);
    }

    // SPEC.md §70.2 – Deklarativ presentation
    #[test]
    fn copied_dsp_keeps_the_same_controls_and_units() {
        let mut m = Model::default();
        for id in [0, 1] {
            let custom = m.add(model::Unit::Code, 0., 0.);
            let source = m.nodes[id].source();
            m.set_code(custom, &source).unwrap();
            let a = &m.nodes[id];
            let b = &m.nodes[custom];
            assert_eq!(a.inputs(), b.inputs());
            assert_eq!(a.expanded_height(), b.expanded_height());
            for i in 0..a.values.len() {
                assert_eq!(a.value_label(i, 16), b.value_label(i, 16));
            }
        }
        let env = &m.nodes[1];
        assert_eq!(
            [0, 1, 2, 3].map(|i| env.value_label(i, 16)),
            ["10 ms", "100 ms", "70.0%", "250 ms"]
        );
        let hz = &m.nodes[0].inputs()[9];
        assert_eq!(hz.slider_value(0.5), 16.);
        assert_eq!(hz.fraction(16.), 0.5);
        assert_eq!(m.nodes[0].value_label(9, 16), "4.000 Hz");
    }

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
            d.click_choice(0, 8, expected as usize, &bus);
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
        osc.values[12] = 0.25;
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

    // SPEC.md §37.4 – Signalingångar med konstant standardvärde
    #[test]
    fn signal_default_is_only_used_when_disconnected() {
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
                r#"in direct; in fm "Freq Mod" = -0.25;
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
        assert_eq!(frame, [1., 0.75]);

        d.model
            .set_code(
                id,
                r#"in fm "Freq Mod" = -0.25; in direct;
            audioout l,r; l=0.5+fm; r=direct;"#,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("modulation.json");
        d.model.save(&path).unwrap();
        let mut model = Model::load(&path).unwrap();
        assert!(model.nodes[id].inputs()[0].signal_only());
        for expected in [1., 0.25] {
            let mut voice = model.build_lanes(48000, 1).unwrap().pop().unwrap();
            let patch = model.build_stack(48000).unwrap();
            let mut input = synthen::vm::Frame::default();
            assert_eq!(voice.process(&mut input).audio, [expected, 0.75]);
            assert_eq!(patch.voice().process(&mut input), [expected, 0.75]);
            model.wires.retain(|w| w.input != 0);
        }
    }

    // SPEC.md §37.4 – Signalingångar med konstant standardvärde
    #[test]
    fn signal_is_only_a_cable_on_an_edited_factory_node() {
        let mut d = Designer::default();
        let id = d.model.add(model::Unit::Oscillator, 320., 45.);
        let source = r#"in wave "Wave Mod"; in a; in b; in c; in d; in e; in f; in g;"#;
        d.model
            .set_code(id, &format!("{source} param depth;"))
            .unwrap();
        let node = &d.model.nodes[id];
        assert_eq!(node.selector_len(0), None);
        assert_eq!(node.inputs()[0].label(), "Wave Mod");
        assert_eq!(node.values[0], 0.);
        assert!(node.connectable(0));
        assert!(node.connectable(7));
        assert!(!node.connectable(8));
        assert!(d.model.set_code(id, &format!("{source} in h;")).is_err());
    }

    // SPEC.md §37.4 – Signalingångar med konstant standardvärde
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
            "{controls} in a; in b; in c; in d; in e; in depth; audioout l,r; l=depth; r=p9;"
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
        d.drag_control(id, 9, 0.25, &bus);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("controls.json");
        d.model.save(&path).unwrap();
        let model = Model::load(&path).unwrap();
        assert_eq!(model.nodes[id].values.len(), 16);
        let mut voice = model.build_lanes(48000, 1).unwrap().pop().unwrap();
        let patch = model.build_stack(48000).unwrap();
        let fixed = model.build_fixed_stack(48000).unwrap();
        let mut frame = synthen::vm::Frame::default();
        assert_eq!(voice.process(&mut frame).audio, [0.5, -0.5]);
        assert_eq!(patch.voice().process(&mut frame), [0.5, -0.5]);
        assert_eq!(fixed.voice().process(&mut frame), [0.5, -0.5]);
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
        d.click_choice(id, 0, 1, &bus);
        let node = &d.model.nodes[id];
        assert_eq!(
            node.inputs()[0]
                .control
                .as_ref()
                .unwrap()
                .display(node.values[0]),
            "BP"
        );
        d.drag_control(id, 1, 1., &bus);
        d.drag_control(id, 2, 0.5, &bus);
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
    fn wave_knob_steps_without_a_cable_and_adsr_knobs_have_no_sockets() {
        let mut d = Designer::default();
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
        for expected in [1., 2., 3., 4., 5., 6., 0.] {
            d.drag_control(osc, 2, expected / 6., &bus);
            assert_eq!(d.model.nodes[osc].values[2], expected);
            assert!(d.drag.is_none());
        }
        assert!(!d.model.nodes[osc].connectable(2));
        assert!(!d.model.connect(env, osc, 2));
        for (i, name) in ["attack", "decay", "sustain", "release"].iter().enumerate() {
            let [x, y] = d.input(env, i);
            assert_eq!(d.hit_input([x, y]), None);
            assert_eq!(d.model.nodes[env].inputs()[i].name, *name);
            d.drag_control(env, i, 1., &bus);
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
        for unit in model::factory_units() {
            let mut d = Designer::default();
            let id = d.model.add(unit, 320., 45.);
            d.mouse = d.view().screen([420., 60.]);
            d.double_click_dsp(id, &bus);
            let code = d.draft.as_ref().unwrap();
            assert_eq!(code.id, Some(id));
            assert_eq!(code.source(), d.model.nodes[id].source());
        }
        let mut d = Designer::default();
        let id = d.model.add(model::Unit::Filter, 320., 45.);
        d.model
            .set_code(id, "param mode; in signal; out value; value = signal;")
            .unwrap();
        assert!(!d.model.nodes[id].connectable(0));
        assert_eq!(d.hit_input(d.input(id, 1)), Some((id, 1)));
        for mode in [1., 2., 3., 0.] {
            d.click_choice(id, 0, mode as usize, &bus);
            assert_eq!(d.model.nodes[id].values[0], mode);
        }
        for mode in [Expanded, Compact, Minimal] {
            d.model.set_mode(0, mode);
            let [x, y] = d.input(0, 0);
            let sockets = (0..d.model.nodes[0].compact_height() as usize)
                .filter_map(|dy| d.hit_input([x, y + dy as f32]))
                .filter(|&(node, _)| node == 0)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(sockets.len(), 3);
            for i in [3, 7, 11] {
                assert_eq!(d.hit_input(d.input(0, i)), Some((0, i)));
            }
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn oscillator_semitones_are_whole() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.drag_control(0, 4, 49. / 96., &bus);
        assert_eq!(d.model.nodes[0].values[4], 1.);
    }

    // SPEC.md §5 – Noder i schemat
    #[test]
    fn saved_modes_have_identical_compact_sockets_and_audio() {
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
        let compact = d.input(2, 1);
        let mut screen = Screen::new(vec![0.; 640]);
        d.selected = Some(2);
        for mode in [Compact, Minimal, Expanded] {
            d.model.set_mode(2, mode);
            assert_eq!(d.input(2, 1), compact);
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
        d.model.set_mode(2, original.nodes[2].mode);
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
        assert!(matches!(d.drag, Some(Drag::Press(2, _, _))));
        let before = d.model.clone();
        d.viewport(1120, 690, [2., 2.], [20., 15.]);
        assert_eq!(d.canvas.logical([320., 180.]), [600., 330.]);
        assert_eq!(d.view().zoom, 1.);
        assert_eq!(d.model, before);
    }
}

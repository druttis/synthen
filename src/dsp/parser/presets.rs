use super::*;
use std::collections::HashSet;

impl<'a> Parser<'a> {
    // Defer assignments until all parameter types and conditional defaults
    // are known. Preset blocks have no nesting or executable statements.
    pub(super) fn preset_block(&mut self) -> Result<&'a [Token<'a>], Error> {
        self.expect("preset")?;
        let block = self.tokens;
        self.advance(); // quoted name
        self.expect("{")?;
        while !self.take("}") {
            let token = self.advance();
            if token.text.is_empty() {
                return Err(token.error("unterminated preset"));
            }
        }
        self.take(";");
        Ok(block)
    }

    pub(super) fn resolve_presets(&mut self, blocks: Vec<&'a [Token<'a>]>) -> Result<(), Error> {
        let statements = self.tokens;
        let mut names = HashSet::new();
        for block in blocks {
            self.tokens = block;
            let token = self.peek();
            let name = self.label()?.trim().to_owned();
            if name.is_empty() || !names.insert(name.to_lowercase()) {
                return Err(token.error("expected a unique, non-empty preset name"));
            }
            self.expect("{")?;
            let mut assignments = HashMap::new();
            while !self.take("}") {
                let key = self.identifier()?;
                let binding = self
                    .names
                    .get(key.text)
                    .map(|slot| &self.program.bindings[slot.0])
                    .filter(|b| b.kind == Kind::Parameter)
                    .ok_or_else(|| key.error("expected a parameter name"))?;
                let integer = binding.control.as_ref().is_some_and(|c| {
                    c.is_integer() || matches!(c.kind, ControlKind::Percent { .. })
                });
                self.expect("=")?;
                let start = self.peek();
                let raw = if let Some(&(ty, _)) = self.selectors.get(key.text) {
                    f32::from(self.choice(ty)?)
                } else if integer {
                    self.signed_integer()? as f32
                } else {
                    self.signed_number()?
                };
                if assignments.insert(key.text, (start, raw)).is_some() {
                    return Err(key.error("duplicate preset assignment"));
                }
                self.expect(";")?;
            }

            // Selectors are enums, so their raw values already equal the DSP
            // values. No dependence on assignment order or instance history.
            let selector = |id: &str| {
                assignments
                    .get(id)
                    .map_or_else(|| self.selectors[id].1, |&(_, value)| value)
            };
            let mut values = Vec::new();
            for binding in self
                .program
                .bindings
                .iter()
                .filter(|b| b.kind == Kind::Parameter)
            {
                let given = assignments.get(binding.name.as_str());
                let Some(base) = &binding.control else {
                    values.push(given.map_or(binding.initial, |&(_, x)| x));
                    continue;
                };
                let (control, default, _) = base.resolve(selector).unwrap_or((
                    base,
                    base.base_default().unwrap_or(binding.initial),
                    true,
                ));
                values.push(match given {
                    Some(&(start, raw)) => {
                        control.initial(Some(raw)).map_err(|e| start.error(&e))?
                    }
                    None => default,
                });
            }
            self.program.presets.push(Preset { name, values });
        }
        self.tokens = statements;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NODE: &str = r#"
        enum Mode { Ms, Sync };
        in signal;
        param u16 time range 1, 1000 default 250 {
            when mode == Mode.Sync { range 1, 64 default 8 }
        };
        param Mode mode default Mode.Sync;
        nparam pan default -25;
        uparam gain default 100 {
            when mode == Mode.Sync { visible false default 50 }
        };
        out y;
        y = signal * gain;
    "#;

    // SPEC.md §79.1 – Deklaration och värden
    #[test]
    fn resolves_the_selected_mode_before_values_and_hidden_defaults() {
        let p = compile(&format!(
            r#"
            preset "  Manual  " {{ time = 975; pan = -100; mode = Mode.Ms; }};
            preset "Defaults" {{}}
            preset "Long" {{ mode = Mode.Ms; gain = 75; }}
            preset "Short" {{ time = 64; }}
            {NODE}
        "#
        ))
        .unwrap();
        let names: Vec<_> = p.presets.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Manual", "Defaults", "Long", "Short"]);
        assert_eq!(p.presets[0].values, [975., 0., -1., 1.]);
        assert_eq!(p.presets[1].values, [8., 1., -0.25, 0.5]);
        assert_eq!(p.presets[2].values, [250., 0., -0.25, 0.75]);
        assert_eq!(p.presets[3].values, [64., 1., -0.25, 0.5]);
    }

    // SPEC.md §79.1 – Deklaration och värden
    #[test]
    fn legacy_defaults_and_raw_scales_coexist_with_a_parameter_named_preset() {
        let p = compile(
            r#"
            param preset = 1.5;
            nparam depth "Depth" [-2, 2] = 0.5;
            param pitch "Pitch" [-12, 12];
            param f32 mix;
            preset "Reset" {}
            preset "Wide" { preset = -2; depth = -1; pitch = 7; mix = .625; }
            out y; y = preset + depth;
        "#,
        )
        .unwrap();
        assert_eq!(p.presets[0].values, [1.5, 0.25, 0., 0.]);
        assert_eq!(p.presets[1].values, [-2., -0.5, 7., 0.625]);
    }

    // SPEC.md §79.1 – Deklaration och värden
    #[test]
    fn rejects_invalid_blocks_and_out_of_range_values_for_the_final_mode() {
        for code in [
            r#"preset " " {}"#,
            r#"preset "Name" {} preset " NAME " {}"#,
            r#"preset "X" {"#,
            r#"preset "X" { time = 3 }"#,
            r#"preset "X" { time = 1; time = 2; }"#,
            r#"preset "X" { signal = 1; }"#,
            r#"preset "X" { y = 1; }"#,
            r#"float z; preset "X" { z = 1; }"#,
            r#"preset "X" { unknown = 1; }"#,
            r#"preset "X" { mode = 1; }"#,
            r#"preset "X" { mode = Mode.Unknown; }"#,
            r#"enum Other { Sync }; preset "X" { mode = Other.Sync; }"#,
            r#"preset "X" { gain = Mode.Sync; }"#,
            r#"preset "X" { time = 65; mode = Mode.Sync; }"#,
            r#"preset "X" { time = 65; }"#,
            r#"preset "X" { time = 2.5; }"#,
            r#"preset "X" { pan = 0.2; }"#,
            r#"preset "X" { gain = -1; }"#,
            r#"preset "X" { time = 2 + 3; }"#,
            r#"param f32 v; preset "X" { v = 1e99; }"#,
            r#"param f32 v; preset "X" { v = NaN; }"#,
        ] {
            assert!(compile(&format!("{code} {NODE}")).is_err(), "{code}");
        }
        assert!(compile_project(r#"preset "X" {}"#, NODE).is_err());
    }

    // SPEC.md §79.3 – Bibliotek och export
    #[test]
    fn rename_preserves_preset_source_and_identity_ignores_presets() {
        let block = r#"preset "Echo" { mode = Mode.Ms; time = 25; }"#;
        let code = format!(r#"label "Before"; {block} {NODE}"#);
        let renamed = with_label(&code, "After").unwrap();
        assert!(renamed.contains(block));
        assert_eq!(
            node_identity(&renamed).unwrap(),
            node_identity(NODE).unwrap()
        );
    }
}

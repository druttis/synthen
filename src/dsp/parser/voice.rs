use super::*;

const TRANSPORT: [&str; 14] = [
    "RPB",
    "SONGLEN",
    "PATLEN",
    "LINELEN",
    "SAMPLELEN",
    "$sample",
    "$songpos",
    "$pat",
    "$patpos",
    "$line",
    "$time",
    "$rowphase",
    "$beat",
    "$progress",
];

pub(super) fn transport(name: &str) -> Option<(u8, &'static str)> {
    let index = TRANSPORT.iter().position(|&s| s == name)?;
    Some((index as u8, TRANSPORT[index]))
}

impl Parser<'_> {
    pub(super) fn builtin_value(&mut self, token: Token<'_>) -> Result<Value, Error> {
        if self.in_project || self.params.is_some() {
            return Err(token.error("built-in variables require a node"));
        }
        if let Some((slot, name)) = transport(token.text) {
            return Ok(self.source_value(name, Kind::Transport(slot)));
        }
        let (name, kind) = match token.text {
            "$note" | "$frequency" | "$rate" => ("$note", Kind::Note),
            "$value" => ("$value", Kind::Velocity),
            "$velocity" => ("$velocity", Kind::Velocity),
            "$gate" => ("$gate", Kind::Gate),
            "$trigger" => ("$trigger", Kind::Trigger),
            _ => return Err(token.error("unknown built-in variable")),
        };
        // Keep the frame's float representation, including for the pitch
        // calculation. Only an explicit $note expression needs a cast.
        let input = self.source_value(name, kind);
        match token.text {
            "$note" => Ok(self.cast(input, Type::Int)),
            "$frequency" | "$rate" => {
                let reference = self.emit(Op::Literal(58.));
                let distance = self.binary(Binary::Sub, input, reference);
                let octave = self.emit(Op::Literal(12.));
                let exponent = self.binary(Binary::Div, distance, octave);
                let ratio = self.emit(Op::Unary(Unary::Exp2, exponent));
                let tuning = self.emit(Op::Literal(440.));
                let hz = self.binary(Binary::Mul, ratio, tuning);
                if token.text == "$rate" {
                    let sr = self.emit(Op::Global(Global::SampleRate));
                    Ok(self.binary(Binary::Div, hz, sr))
                } else {
                    Ok(hz)
                }
            }
            _ => Ok(input),
        }
    }

    fn source_value(&mut self, name: &'static str, kind: Kind) -> Value {
        let slot = *self.names.entry(name).or_insert_with(|| {
            let slot = Slot(self.program.bindings.len());
            self.program.bindings.push(Binding {
                name: name.into(),
                kind,
                initial: 0.,
                integer: matches!(kind, Kind::Transport(0..=9)).then_some(0),
                length: None,
                port_label: None,
                control: None,
                table: None,
            });
            slot
        });
        self.read(slot, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §110 – Transport och låtkonstanter
    #[test]
    fn transport_is_read_only_and_positions_are_integers() {
        for (i, name) in TRANSPORT.iter().enumerate() {
            let p = compile(&format!("out x; x={name}+{name};")).unwrap();
            assert_eq!(p.bindings.len(), 2);
            assert_eq!(p.bindings[1].kind, Kind::Transport(i as u8));
            assert_eq!(
                p.bindings[1].ty(),
                if i < 10 { Type::Int } else { Type::Float }
            );
            assert!(compile(&format!("float {name};")).is_err());
            assert!(compile(&format!("out x; x={name}; {name}=0;")).is_err());
        }
    }

    // SPEC.md §109 – Skrivskyddade DSP-variabler
    #[test]
    fn pitch_expressions_share_the_note_input_and_leave_local_names_free() {
        let p = compile("int note; float value; note=$note; value=$velocity+$gate+$trigger+$frequency+$rate+note;").unwrap();
        assert_eq!(
            p.bindings.iter().filter(|b| b.kind == Kind::Note).count(),
            1
        );
        assert_eq!(
            p.bindings
                .iter()
                .filter(|b| b.name.starts_with('$'))
                .count(),
            4
        );
        for name in ["velocity", "gate", "trigger", "frequency", "rate"] {
            assert!(compile(&format!("int i; i=${name};")).is_err());
        }
    }

    // SPEC.md §109 – Skrivskyddade DSP-variabler
    #[test]
    fn reserved_variables_cannot_be_declared_written_or_captured() {
        for src in [
            "int $note;",
            "out x; x=$note; $note=58;",
            "$rate=1;",
            "out x; x=$SR;",
            "out x; x=$;",
            "fn f(x) { return x+$gate; }",
        ] {
            assert!(compile(src).is_err(), "{src}");
        }
        assert!(compile_project("fn f(x) { return x+$note; }", "").is_err());
    }
}

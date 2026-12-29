use super::*;
use std::collections::BTreeSet;

impl Parser<'_> {
    // Keep assignments, indexing and calls to a function named switch valid.
    // Expressions cannot contain either a block or a statement terminator.
    pub(super) fn starts_switch(&self) -> bool {
        self.peek().text == "switch"
            && self
                .tokens
                .iter()
                .find(|t| matches!(t.text, "{" | ";" | "}"))
                .is_some_and(|t| t.text == "{")
    }

    // Called after the first label, before entering its block. A single
    // test, even with a default, needs no extra slot for the selector.
    fn another_case(&self) -> bool {
        let mut depth = 0usize;
        for (i, token) in self.tokens.iter().enumerate() {
            match token.text {
                "{" => depth += 1,
                "}" if depth == 0 => return false,
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        return self.tokens.get(i + 1).is_some_and(|t| t.text == "case");
                    }
                }
                "" => break,
                _ => {}
            }
        }
        false
    }

    fn selector_slot(&mut self) -> Slot {
        // Once a block starts, no later label in that switch is tested.
        // Nested switches can therefore reuse this private word, including
        // after inlining project functions. No user identifier contains @.
        if let Some(i) = self
            .program
            .bindings
            .iter()
            .position(|b| b.name == "@switch")
        {
            return Slot(i);
        }
        let slot = Slot(self.program.bindings.len());
        self.program.bindings.push(Binding {
            name: "@switch".into(),
            kind: Kind::Local,
            port_label: None,
            initial: 0.,
            integer: Some(0),
            length: None,
            table: None,
            control: None,
        });
        slot
    }

    pub(super) fn switch_statement(&mut self, depth: usize) -> Result<(), Error> {
        self.expect("switch")?;
        let start = self.peek();
        let mut selector = self.expr(1, 0)?;
        if self.ty(selector) != Type::Int {
            return Err(start.error("switch expression must be an int"));
        }
        self.expect("{")?;
        let mut labels = BTreeSet::new();
        loop {
            self.expect("case")?;
            let token = self.peek();
            let label = if self.enums.contains_key(token.text) {
                self.advance();
                i32::from(self.enum_member(token)?)
            } else {
                self.signed_integer()?
            };
            if !labels.insert(label) {
                return Err(token.error("duplicate case value"));
            }
            if labels.len() == 1 {
                let direct = match self.program.ops[selector.0] {
                    Op::Integer(_) => true,
                    Op::Read(s) => self.program.bindings[s.0].kind == Kind::Parameter,
                    _ => false,
                };
                // Stack export defers expressions until their consumer.
                // Materialize a dynamic selector before the first comparison.
                if !direct && self.another_case() {
                    let slot = self.selector_slot();
                    self.emit(Op::Write(slot, selector));
                    selector = self.emit(Op::Read(slot));
                }
            } else {
                self.emit(Op::Else);
                selector = self.emit(self.program.ops[selector.0].clone());
            }
            let value = self.emit(Op::Integer(label));
            let test = self.binary(Binary::Eq, selector, value);
            self.emit(Op::If(test));
            self.block(depth + 1)?;
            if self.peek().text != "case" {
                break;
            }
        }
        if self.take("default") {
            self.emit(Op::Else);
            self.block(depth + 1)?;
        }
        self.expect("}")?;
        for _ in labels {
            self.emit(Op::EndIf);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §55.1 – switch, case och default
    #[test]
    fn signed_labels_and_errors() {
        compile("switch 0 {case -2147483648 {} case +2147483647 {} default {}}").unwrap();
        for source in [
            "switch 0.5 {case 1 {}}",
            "switch 0 {}",
            "switch 0 {default {}}",
            "switch 0 {case -0 {} case +0 {}}",
            "switch 0 {case 2 {} case 2 {}}",
            "switch 0 {case 1 {} default {} case 2 {}}",
            "switch 0 {case 1 {} default {} default {}}",
            "switch 0 {case 1.0 {}}",
            "switch 0 {case 2147483648 {}}",
            "switch 0 {case -2147483649 {}}",
            "switch 0 {case 1+2 {}}",
            "switch 0 {case 0 {break;}}",
            "switch 0 {case 0 {",
        ] {
            assert!(compile(source).is_err(), "{source}");
        }
    }

    // SPEC.md §55.1 – switch, case och default
    #[test]
    fn old_identifiers_still_work() {
        compile("int switch; int case; int default; switch=1; case=switch; default=case;").unwrap();
        compile("int switch[2]; switch[1]+=1; switch switch[1] {case 1 {switch[0]=1;}}").unwrap();
        compile("fn switch(x){return x;} out y; switch(1); switch (1) {case 1 {y=switch(2);}}")
            .unwrap();
    }

    // SPEC.md §55.6 – Specialisering
    #[test]
    fn fixed_choices_have_the_same_ir_as_direct_tests() {
        let declarations = r#"param mode "Mode" [0,2]; out y;"#;
        let select = "switch mode {case 0 {y=1;} case 1 {y=2;} default {y=3;}}";
        let tests = "if mode==0 {y=1;} else {if mode==1 {y=2;} else {y=3;}}";
        assert_eq!(
            compile(&format!("{declarations}{select}")).unwrap(),
            compile(&format!("{declarations}{tests}")).unwrap()
        );
        let single = compile("switch int(random()) {case 0 {} default {}}").unwrap();
        assert!(single.bindings.is_empty());
    }

    // SPEC.md §55.1 – switch, case och default, §55.7 – Verifiering
    #[test]
    fn nested_and_sequential_choices_share_scratch_and_preserve_draw_count() {
        let block =
            "switch int(random()) {case 0 {switch int(random()) {case 2 {} case 1 {}}} case 1 {}}";
        let ir = compile(&block.repeat(260)).unwrap();
        assert_eq!(ir.bindings.len(), 1);
        assert_eq!(
            ir.ops.iter().filter(|op| matches!(op, Op::Random)).count(),
            520
        );
    }

    // SPEC.md §55.1 – switch, case och default, §55.7 – Verifiering
    #[test]
    fn inlined_project_calls_run_once_and_unmatched_choices_do_nothing() {
        let project = "
            global int count;
            global int result;
            fn advance(){
                switch count {case -1 {count=0;} case -2 {count=1;} default {count+=1;}}
                return count;
            }
            fn choose(){
                switch int(advance()) {
                    case -1 { result=-1; }
                    case 1 {
                        switch count+1 { case 2 {result=7;} case 3 {result=-2;} }
                    }
                    case 2 { result=9; }
                }
                return result;
            }";
        let mut graph = crate::vm::Graph::default();
        graph
            .add_project(project, "audioout l,r; l=choose(); r=count;")
            .unwrap();
        let patch = graph.compile(48000).unwrap();
        let mut voice = patch.voice();
        for expected in [[7., 1.], [9., 2.], [9., 3.]] {
            assert_eq!(
                voice.process(&mut crate::vm::Frame::default()).audio,
                expected
            );
        }
    }
}

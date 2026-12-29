//! Project-level declarations use the same expression and statement parser
//! as node code. Keep their namespace separate so a local name can shadow it.
use super::*;

// Keep the editor source and direct lowering in lockstep. The wrappers
// can also be copied into Project Code and run through normal fn expansion.
macro_rules! standard_library {
    ($($name:literal => $op:ident),+ $(,)?) => {
        pub const STANDARD_LIBRARY: &str = concat!(
            "// The builtin_ primitives bypass project and node overrides.\n",
            "// Copy a function into Project Code to replace it.\n",
            "fn random() { return builtin_random(); }\n",
            $("fn ", $name, "(x) { return builtin_", $name, "(x); }\n",)+
        );

        pub(super) fn unary(name: &str) -> Option<Unary> {
            match name {
                $($name => Some(Unary::$op),)+
                _ => None,
            }
        }
    };
}

standard_library! {
    "fract" => Fract,
    "sin" => Sin,
    "abs" => Abs,
    "floor" => Floor,
    "exp2" => Exp2,
}

pub(super) fn arity(name: &str) -> Option<usize> {
    if name == "random" {
        Some(0)
    } else {
        unary(name).map(|_| 1)
    }
}

pub fn compile_project(project: &str, source: &str) -> Result<Program, Error> {
    parse_project(project, source).map(|(program, _)| program)
}

pub fn validate_project(project: &str) -> Result<(), Error> {
    compile_pre_sample(project).map(|_| ())
}

/// Compile the player's once-per-sample entry point separately from node code.
pub fn compile_pre_sample(project: &str) -> Result<Option<Program>, Error> {
    let tokens = lex(project)?;
    let mut parser = project_parser(&tokens)?;
    let Some(id) = parser.function_id("pre_sample") else {
        return Ok(None);
    };
    parser.emit(Op::Call(id, Vec::new()));
    parser.finish_project()?;
    Ok(Some(parser.program))
}

#[derive(Default)]
pub(super) struct Symbols<'a> {
    pub(super) globals: HashMap<&'a str, Slot>,
    pub(super) constants: HashMap<&'a str, Op>,
    functions: HashMap<&'a str, usize>,
    binding_count: usize,
}

impl Symbols<'_> {
    pub(super) fn is_declared(&self, name: &str) -> bool {
        self.globals.contains_key(name) || self.constants.contains_key(name)
    }
}

impl<'a> Parser<'a> {
    pub(super) fn function_id(&self, name: &str) -> Option<usize> {
        self.functions
            .get(name)
            .or_else(|| self.project.functions.get(name))
            .copied()
    }

    // Only the exact library wrappers may take the primitive fast path.
    // In particular, abs(int) must stay an integer after copying the library.
    pub(super) fn direct_function(&self, name: &str) -> Option<usize> {
        let id = self.function_id(name)?;
        let f = &self.program.functions[id];
        let wrapper = match f.ops.as_slice() {
            [Op::Random] => name == "random",
            [Op::Parameter(0), Op::Unary(op, Value(0))] => unary(name) == Some(*op),
            _ => false,
        };
        (!wrapper).then_some(id)
    }

    fn project_table(&mut self, elements: &mut usize) -> Result<(), Error> {
        let name = self.identifier()?;
        if name.text == "BPM"
            || self.project.is_declared(name.text)
            || self.functions.contains_key(name.text)
        {
            return Err(name.error("duplicate or reserved declaration"));
        }
        self.expect("[")?;
        self.expect("]")?;
        self.expect("=")?;
        self.expect("{")?;
        let mut values = Vec::new();
        loop {
            let token = self.advance();
            values.push(
                token
                    .text
                    .parse::<u16>()
                    .map_err(|_| token.error("expected integer in 0..65535"))?,
            );
            if *elements + values.len() > 1024 {
                return Err(name.error("project tables exceed 1024 elements"));
            }
            if self.take("}") {
                break;
            }
            self.expect(",")?;
        }
        self.expect(";")?;
        let slot = Slot(self.program.bindings.len());
        self.project.globals.insert(name.text, slot);
        // Keep table identifiers disjoint from writable project offsets.
        let offset = crate::random::PROJECT_WORDS + *elements;
        *elements += values.len();
        self.program.bindings.push(Binding {
            name: format!("@project:{offset}"),
            port_label: None,
            kind: Kind::Local,
            initial: 0.,
            integer: Some(0),
            control: None,
            length: Some(values.len()),
            table: Some(values.into()),
        });
        Ok(())
    }

    pub(super) fn project_declarations(&mut self) -> Result<(), Error> {
        let mut words = 0;
        let mut elements = 0;
        while !self.peek().text.is_empty() {
            if self.take("fn") {
                self.define_function()?;
                continue;
            }
            let constant = self.take("const");
            if constant && self.take("uint16") {
                self.project_table(&mut elements)?;
                continue;
            }
            let accum = !constant && self.take("accum");
            if !constant && !accum && !self.take("global") {
                return Err(self
                    .peek()
                    .error("expected global, accum, const or fn in Project Code"));
            }
            let ty = if !accum && self.take("int") {
                Type::Int
            } else {
                self.expect("float")?;
                Type::Float
            };
            let name = self.peek();
            if accum && name.text == "BPM" {
                return Err(name.error("BPM is reserved for project tempo"));
            }
            if self.project.is_declared(name.text) {
                return Err(name.error("duplicate declaration"));
            }
            let initialized = self.tokens.get(1).is_some_and(|tok| tok.text == "=");
            self.declare(Kind::Local, ty, false)?;
            let slot = self.names.remove(name.text).unwrap();
            self.expect(";")?;
            if constant {
                let b = self.program.bindings.pop().unwrap();
                if !initialized || b.length.is_some() {
                    return Err(name.error("expected a scalar constant with an initializer"));
                }
                let op = b.integer.map_or(Op::Literal(b.initial), Op::Integer);
                self.project.constants.insert(name.text, op);
            } else {
                let b = &mut self.program.bindings[slot.0];
                if b.length.is_some() && (b.integer.unwrap_or(0) != 0 || b.initial.to_bits() != 0) {
                    return Err(name.error("project arrays must be zero-initialized"));
                }
                b.name = if accum {
                    if initialized || b.length.is_some() {
                        return Err(
                            name.error("expected a scalar accumulator without an initializer")
                        );
                    }
                    format!("@accum:{words}")
                } else {
                    format!("@project:{words}")
                };
                self.project.globals.insert(name.text, slot);
                words += b.length.unwrap_or(1);
                if words > 1024 {
                    return Err(name.error("project memory exceeds 1024 words"));
                }
            }
        }
        self.project.functions = std::mem::take(&mut self.functions);
        self.project.binding_count = self.program.bindings.len();
        Ok(())
    }

    pub(super) fn finish_project(&mut self) -> Result<(), Error> {
        let count = self.project.binding_count;
        let token = self.peek();
        let ir = &mut self.program;
        // Function side effects must be visible to both the reference VM and
        // export optimizers. Expansion happens before either sees the program.
        if ir.ops.iter().any(|op| matches!(op, Op::Call(..))) {
            crate::dsp::expand::expand(ir).map_err(|detail| token.error(&detail))?;
        } else {
            ir.functions.clear();
        }
        if count == 0 {
            return Ok(());
        }

        // Local node bindings remain in declaration order. Prune unused project
        // slots without changing their physical addresses in other patches.
        let mut keep = vec![false; count];
        for op in &ir.ops {
            if let Op::Read(s)
            | Op::Write(s, _)
            | Op::Index(s, _)
            | Op::SetIndex(s, ..)
            | Op::Loop(s, _) = op
                && s.0 < count
            {
                keep[s.0] = true;
            }
        }
        // Node ports must have the same indices with or without project code.
        let mut remap: Vec<_> = (0..ir.bindings.len())
            .map(|i| Slot(i.saturating_sub(count)))
            .collect();
        let project: Vec<_> = ir.bindings.drain(..count).collect();
        for (i, binding) in project.into_iter().enumerate() {
            if keep[i] {
                remap[i] = Slot(ir.bindings.len());
                ir.bindings.push(binding);
            }
        }
        for op in &mut ir.ops {
            if let Op::Read(s)
            | Op::Write(s, _)
            | Op::Index(s, _)
            | Op::SetIndex(s, ..)
            | Op::Loop(s, _) = op
            {
                *s = remap[s.0];
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §62.1 – Funktioner
    #[test]
    fn rounding_primitives_preserve_identifiers_and_user_defined_calls() {
        let p = compile_project(
            "fn ceil(a,b) { return a+b; }",
            "fn round(x) { return x; } out y; y=ceil(round(2.5), 1);",
        )
        .unwrap();
        assert!(
            !p.ops
                .iter()
                .any(|op| matches!(op, Op::Unary(Unary::Round | Unary::Ceil, _)))
        );
        compile("float round; int ceil; out y; round=1.5; ceil=round(round); y=ceil(ceil);")
            .unwrap();
        compile("int i; i=round(2147483647)-1;").unwrap();
        assert!(compile("int i; i=ceil(1.25);").is_err());
    }

    // SPEC.md §49.1 – Konstantarrayer i Project DSP
    #[test]
    fn project_table_checks_storage_and_initializers() {
        let values = vec!["65535"; 1023].join(",");
        let project = format!(
            "global int writable[1024]; const uint16 a[]={{0}}; const uint16 b[]={{ {values} }};"
        );
        validate_project(&project).unwrap();
        assert!(validate_project(&format!("{project} const uint16 c[]={{1}};")).is_err());
        for list in ["", "-1", "65536", "1.5", "1+2", "0,,3"] {
            assert!(
                validate_project(&format!("const uint16 a[]={{ {list} }};")).is_err(),
                "{list}"
            );
        }
    }

    // SPEC.md §49.1 – Konstantarrayer i Project DSP
    #[test]
    fn project_table_checks_namespace_writes_and_indices() {
        let project = "const uint16 a[]={1,65535};";
        for decl in [
            project,
            "global int a;",
            "const int a=1;",
            "fn a(){return 1;}",
        ] {
            assert!(validate_project(&format!("{decl} {project}")).is_err());
            assert!(validate_project(&format!("{project} {decl}")).is_err());
        }
        for statement in [
            "a[0]=1;",
            "a[1]+=1;",
            "int x; x=a[-1];",
            "int x; x=a[2];",
            "int x; x=a[0.5];",
        ] {
            assert!(compile_project(project, statement).is_err(), "{statement}");
        }
        assert!(validate_project(&format!("{project} fn pre_sample(){{ a[0]=0; }}")).is_err());
        compile_project(project, "int a[2]; a[1]=7;").unwrap();
    }
}

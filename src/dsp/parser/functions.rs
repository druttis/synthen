use super::*;
use std::mem;

impl<'a> Parser<'a> {
    pub(super) fn define_function(&mut self) -> Result<(), Error> {
        let name = self.identifier()?;
        if self.names.contains_key(name.text) || self.functions.contains_key(name.text) {
            return Err(name.error("duplicate declaration"));
        }

        self.expect("(")?;
        let mut params = HashMap::new();
        let mut parameters = Vec::new();
        if !self.take(")") {
            loop {
                let param = self.identifier()?;
                if param.text == name.text || self.functions.contains_key(param.text) {
                    return Err(param.error("parameter shadows function"));
                }
                if params.insert(param.text, parameters.len()).is_some() {
                    return Err(param.error("duplicate parameter"));
                }
                parameters.push(param.text.to_owned());
                if !self.take(",") {
                    break;
                }
            }
            self.expect(")")?;
        }

        self.expect("{")?;
        self.expect("return")?;
        self.params = Some(params);
        let outer_ops = mem::take(&mut self.program.ops);
        let outer_types = mem::take(&mut self.program.types);
        let result = self.expr(1, 0).map(|value| self.cast(value, Type::Float));
        let ops = mem::replace(&mut self.program.ops, outer_ops);
        let types = mem::replace(&mut self.program.types, outer_types);
        self.params = None;
        let result = result?;
        self.expect(";")?;
        self.expect("}")?;

        // Only completed definitions are callable, so a body cannot call itself.
        self.functions
            .insert(name.text, self.program.functions.len());
        self.program.functions.push(Function {
            name: name.text.to_owned(),
            parameters,
            ops,
            types,
            result,
        });
        Ok(())
    }

    pub(super) fn call(
        &mut self,
        token: Token<'a>,
        index: usize,
        depth: usize,
    ) -> Result<Value, Error> {
        self.expect("(")?;
        let arity = self.program.functions[index].parameters.len();
        let mut args = Vec::new();
        if !self.take(")") {
            loop {
                let arg = self.expr(1, depth + 1)?;
                args.push(self.cast(arg, Type::Float));
                if !self.take(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        if args.len() != arity {
            return Err(token.error(&format!("expected {arity} arguments")));
        }
        Ok(self.emit(Op::Call(index, args)))
    }
}

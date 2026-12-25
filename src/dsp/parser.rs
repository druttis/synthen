use super::lexer::{Token, lex};
use super::*;
use std::collections::HashMap;

pub fn compile(source: &str) -> Result<Program, Error> {
    let tokens = lex(source)?;
    let mut p = Parser {
        tokens: &tokens,
        names: HashMap::new(),
        program: Program::default(),
    };
    while let Some(kinds) = declaration(p.peek().text) {
        p.advance();
        for (i, &kind) in kinds.iter().enumerate() {
            if i != 0 {
                p.expect(",")?;
            }
            p.declare(kind)?;
        }
        p.expect(";")?;
    }
    while !p.peek().text.is_empty() {
        p.statement(0)?;
    }
    Ok(p.program)
}

fn declaration(keyword: &str) -> Option<&'static [Kind]> {
    use Kind::*;
    Some(match keyword {
        "in" => &[Input],
        "out" => &[Output],
        "state" => &[State],
        "gtin" => &[Gate, Trigger],
        "aout" => &[Active],
        "nin" => &[Note],
        "vin" => &[Velocity],
        "audioin" => &[AudioInLeft, AudioInRight],
        "audioout" => &[AudioOutLeft, AudioOutRight],
        _ => return None,
    })
}

fn global(name: &str) -> Option<Global> {
    Some(match name {
        "SR" => Global::SampleRate,
        "DT" => Global::SamplePeriod,
        "PI" => Global::Pi,
        "TAU" => Global::Tau,
        _ => return None,
    })
}

fn function(name: &str) -> Option<Unary> {
    Some(match name {
        "abs" => Unary::Abs,
        "sin" => Unary::Sin,
        "floor" => Unary::Floor,
        "fract" => Unary::Fract,
        "exp2" => Unary::Exp2,
        _ => return None,
    })
}

fn infix(text: &str) -> Option<(u8, Binary)> {
    use Binary::*;
    Some(match text {
        "||" => (1, Or),
        "&&" => (2, And),
        "==" => (3, Eq),
        "!=" => (3, Ne),
        "<" => (4, Lt),
        "<=" => (4, Le),
        ">" => (4, Gt),
        ">=" => (4, Ge),
        "+" => (5, Add),
        "-" => (5, Sub),
        "*" => (6, Mul),
        "/" => (6, Div),
        _ => return None,
    })
}

impl Token<'_> {
    fn error(self, detail: &str) -> Error {
        let found = if self.text.is_empty() {
            "end of input"
        } else {
            self.text
        };
        Error {
            line: self.line,
            column: self.column,
            message: format!("{detail}, found '{found}'"),
        }
    }

    fn number(self) -> Option<f32> {
        self.text.parse().ok().filter(|v: &f32| v.is_finite())
    }
}

struct Parser<'a> {
    tokens: &'a [Token<'a>],
    names: HashMap<&'a str, Slot>,
    program: Program,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Token<'a> {
        self.tokens[0]
    }

    fn advance(&mut self) -> Token<'a> {
        let token = self.peek();
        if !token.text.is_empty() {
            self.tokens = &self.tokens[1..];
        }
        token
    }

    fn take(&mut self, text: &str) -> bool {
        if self.peek().text != text {
            return false;
        }
        self.advance();
        true
    }

    fn expect(&mut self, text: &str) -> Result<(), Error> {
        if self.take(text) {
            Ok(())
        } else {
            Err(self.peek().error(&format!("expected '{text}'")))
        }
    }

    fn declare(&mut self, kind: Kind) -> Result<(), Error> {
        let token = self.advance();
        let name = token.text;
        if !matches!(
            name.as_bytes().first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_')
        ) || declaration(name).is_some()
            || global(name).is_some()
            || function(name).is_some()
            || matches!(
                name,
                "min" | "max" | "if" | "else" | "fn" | "return" | "for" | "int" | "float"
            )
        {
            return Err(token.error("expected a non-reserved identifier"));
        }
        let slot = Slot(self.program.bindings.len());
        if self.names.insert(name, slot).is_some() {
            return Err(token.error("duplicate declaration"));
        }
        let initial = if matches!(kind, Kind::Input | Kind::State) && self.take("=") {
            let sign = if self.take("-") {
                -1.0
            } else {
                self.take("+");
                1.0
            };
            let literal = self.advance();
            sign * literal
                .number()
                .ok_or_else(|| literal.error("expected numeric initializer"))?
        } else {
            0.0
        };
        self.program.bindings.push(Binding {
            name: name.into(),
            kind,
            initial,
        });
        Ok(())
    }

    fn resolve(&self, token: Token) -> Result<Slot, Error> {
        self.names
            .get(token.text)
            .copied()
            .ok_or_else(|| token.error("unknown binding"))
    }

    fn emit(&mut self, op: Op) -> Value {
        let id = Value(self.program.ops.len());
        self.program.ops.push(op);
        id
    }

    fn block(&mut self, depth: usize) -> Result<(), Error> {
        self.expect("{")?;
        while !self.take("}") {
            if self.peek().text.is_empty() {
                return Err(self.peek().error("expected '}'"));
            }
            self.statement(depth)?;
        }
        Ok(())
    }

    fn statement(&mut self, depth: usize) -> Result<(), Error> {
        if depth >= 64 {
            return Err(self.peek().error("too many nested blocks"));
        }
        if self.take("if") {
            let condition = self.expr(1, 0)?;
            self.emit(Op::If(condition));
            self.block(depth + 1)?;
            if self.take("else") {
                self.emit(Op::Else);
                self.block(depth + 1)?;
            }
            self.emit(Op::EndIf);
            return Ok(());
        }
        let target = self.advance();
        let slot = self.resolve(target)?;
        if !matches!(
            self.program.bindings[slot.0].kind,
            Kind::Output | Kind::State | Kind::Active | Kind::AudioOutLeft | Kind::AudioOutRight
        ) {
            return Err(target.error("cannot assign to input"));
        }
        let assignment = self.advance();
        let op = match assignment.text {
            "=" => None,
            "+=" => Some(Binary::Add),
            "-=" => Some(Binary::Sub),
            "*=" => Some(Binary::Mul),
            "/=" => Some(Binary::Div),
            _ => return Err(assignment.error("expected assignment")),
        };
        let prior = op.map(|operator| (operator, self.emit(Op::Read(slot))));
        let mut result = self.expr(1, 0)?;
        self.expect(";")?;
        if let Some((operator, left)) = prior {
            result = self.emit(Op::Binary(operator, left, result));
        }
        self.emit(Op::Write(slot, result));
        Ok(())
    }

    fn expr(&mut self, minimum: u8, depth: usize) -> Result<Value, Error> {
        if depth >= 64 {
            return Err(self.peek().error("expression nested too deeply"));
        }
        let token = self.advance();
        let mut left = match token.text {
            "(" => {
                let inner = self.expr(1, depth + 1)?;
                self.expect(")")?;
                inner
            }
            "+" => self.expr(7, depth + 1)?,
            "-" | "!" => {
                let op = if token.text == "-" {
                    Unary::Neg
                } else {
                    Unary::Not
                };
                let child = self.expr(7, depth + 1)?;
                self.emit(Op::Unary(op, child))
            }
            "min" | "max" => {
                self.expect("(")?;
                let a = self.expr(1, depth + 1)?;
                self.expect(",")?;
                let b = self.expr(1, depth + 1)?;
                self.expect(")")?;
                let op = if token.text == "min" {
                    Binary::Min
                } else {
                    Binary::Max
                };
                self.emit(Op::Binary(op, a, b))
            }
            name => {
                if let Some(op) = function(name) {
                    self.expect("(")?;
                    let argument = self.expr(1, depth + 1)?;
                    self.expect(")")?;
                    self.emit(Op::Unary(op, argument))
                } else if let Some(g) = global(name) {
                    self.emit(Op::Global(g))
                } else if let Some(number) = token.number() {
                    self.emit(Op::Literal(number))
                } else {
                    let slot = self.resolve(token)?;
                    self.emit(Op::Read(slot))
                }
            }
        };
        while let Some((precedence, op)) = infix(self.peek().text) {
            if precedence < minimum {
                break;
            }
            self.advance();
            let right = self.expr(precedence + 1, depth + 1)?;
            left = self.emit(Op::Binary(op, left, right));
        }
        Ok(left)
    }
}

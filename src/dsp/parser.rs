use super::lexer::{Token, lex};
use super::*;
use std::collections::HashMap;
mod controls;
mod parameters;
mod presets;
mod project;
pub use project::{STANDARD_LIBRARY, compile_pre_sample, compile_project, validate_project};
mod functions;
mod switch;
mod types;
mod voice;

pub fn compile(source: &str) -> Result<Program, Error> {
    compile_project("", source)
}

fn project_parser<'a>(library: &'a [Token<'a>]) -> Result<Parser<'a>, Error> {
    let mut p = Parser {
        tokens: library,
        project: project::Symbols::default(),
        in_project: true,
        active: None,
        names: HashMap::new(),
        enums: HashMap::new(),
        selectors: HashMap::new(),
        pending_controls: Vec::new(),
        functions: HashMap::new(),
        params: None,
        program: Program::default(),
    };
    p.project_declarations()?;
    Ok(p)
}

pub(crate) fn project_words(code: &str) -> Result<usize, String> {
    let tokens = lex(code).map_err(|e| e.to_string())?;
    let p = project_parser(&tokens).map_err(|e| e.to_string())?;
    Ok(p.program
        .bindings
        .iter()
        .filter(|b| b.table.is_none())
        .filter_map(|b| Some(b.project_offset()? + b.length.unwrap_or(1)))
        .max()
        .unwrap_or(0))
}

/// Writable scalar floats in declaration order, before unused bindings are pruned.
pub fn project_float_names(code: &str) -> Result<Vec<String>, String> {
    let tokens = lex(code).map_err(|e| e.to_string())?;
    let p = project_parser(&tokens).map_err(|e| e.to_string())?;
    let mut names: Vec<_> = p
        .project
        .globals
        .into_iter()
        .filter(|(name, slot)| {
            // Legacy project declarations of BPM are shadowed by the tempo.
            let binding = &p.program.bindings[slot.0];
            *name != "BPM" && binding.ty() == Type::Float && binding.length.is_none()
        })
        .collect();
    names.sort_unstable_by_key(|(_, slot)| slot.0);
    Ok(names.into_iter().map(|(name, _)| name.to_owned()).collect())
}

pub(super) fn parse_project(
    project: &str,
    source: &str,
) -> Result<(Program, Option<std::ops::Range<usize>>), Error> {
    let library = lex(project)?;
    let tokens = lex(source)?;
    let mut label_range = None;
    let mut presets = Vec::new();
    let mut p = project_parser(&library)?;
    p.tokens = &tokens;
    p.in_project = false;
    loop {
        if p.peek().text == "preset" && p.tokens[1].text.starts_with('"') {
            presets.push(p.preset_block()?);
            continue;
        }
        if matches!(p.peek().text, "label" | "group") && p.tokens[1].text.starts_with('"') {
            let directive = p.advance();
            let token = p.peek();
            let name = p.label()?;
            if name.trim().is_empty() {
                return Err(token.error(&format!("expected a non-empty node {}", directive.text)));
            }
            let field = if directive.text == "group" {
                &mut p.program.group
            } else {
                label_range = Some(token.start..token.start + token.text.len());
                &mut p.program.label
            };
            if field.is_some() {
                return Err(directive.error(&format!("duplicate node {}", directive.text)));
            }
            *field = Some(name.trim().to_owned());
            p.expect(";")?;
            continue;
        }
        if p.take("fn") {
            p.define_function()?;
            continue;
        }
        let keyword = p.peek().text;
        if matches!(keyword, "enum" | "uparam" | "nparam" | "param")
            && p.typed_declaration(keyword)?
        {
            p.expect(";")?;
            continue;
        }
        if keyword == "modin" {
            return Err(p
                .peek()
                .error("modin was removed. Use in and explicit gain"));
        }
        // Contextual declarations keep older variable and function names valid.
        let Some(kinds) = declaration(keyword).or_else(|| {
            let ports: &[Kind] = match keyword {
                "lastvoice" => &[Kind::LastVoiceLeft, Kind::LastVoiceRight],
                "lasttrack" => &[Kind::LastTrackLeft, Kind::LastTrackRight],
                "lastfx" => &[Kind::LastFxLeft, Kind::LastFxRight],
                _ => return None,
            };
            p.tokens[1]
                .text
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                .then_some(ports)
        }) else {
            break;
        };
        p.advance();
        let ty = if keyword == "int" {
            Type::Int
        } else {
            Type::Float
        };
        for (i, &kind) in kinds.iter().enumerate() {
            if i != 0 {
                p.expect(",")?;
            }
            p.declare(kind, ty, keyword == "nparam")?;
        }
        p.expect(";")?;
    }
    p.resolve_controls()?;
    p.resolve_presets(presets)?;
    while !p.peek().text.is_empty() {
        p.statement(0)?;
    }
    if !project.is_empty() {
        p.finish_project()?;
    }
    Ok((p.program, label_range))
}

fn declaration(keyword: &str) -> Option<&'static [Kind]> {
    use Kind::*;
    Some(match keyword {
        "in" => &[Input],
        "param" | "nparam" => &[Parameter],
        "out" => &[Output],
        "int" | "float" => &[Local],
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
        "afract" => Unary::AFract,
        "phasefloat" => Unary::PhaseFloat,
        "phasesin" => Unary::PhaseSin,
        "phasesaw" => Unary::PhaseSaw,
        "phasesquare" => Unary::PhaseSquare,
        "phasetri" => Unary::PhaseTri,
        _ => return project::unary(name),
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
    project: project::Symbols<'a>,
    in_project: bool,
    active: Option<&'a str>,
    tokens: &'a [Token<'a>],
    names: HashMap<&'a str, Slot>,
    enums: HashMap<&'a str, Vec<parameters::Member<'a>>>,
    selectors: HashMap<&'a str, (&'a str, f32)>,
    pending_controls: Vec<(Slot, Token<'a>, &'a str)>,
    functions: HashMap<&'a str, usize>,
    params: Option<HashMap<&'a str, usize>>,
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

    fn identifier(&mut self) -> Result<Token<'a>, Error> {
        let token = self.advance();
        let name = token.text;
        if !matches!(
            name.as_bytes().first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_')
        ) || declaration(name).is_some()
            || voice::transport(name).is_some()
            || global(name).is_some()
            || function(name).is_some()
            || matches!(
                name,
                "min"
                    | "modin"
                    | "phaseadd"
                    | "max"
                    | "random"
                    | "if"
                    | "else"
                    | "fn"
                    | "return"
                    | "for"
                    | "int"
                    | "float"
            )
        {
            return Err(token.error("expected a non-reserved identifier"));
        }
        Ok(token)
    }

    fn binding_name(&mut self) -> Result<Token<'a>, Error> {
        let token = self.identifier()?;
        let name = token.text;
        let slot = Slot(self.program.bindings.len());
        if self.functions.contains_key(name) || self.names.insert(name, slot).is_some() {
            return Err(token.error("duplicate declaration"));
        }
        Ok(token)
    }

    fn declare(&mut self, kind: Kind, ty: Type, normalized: bool) -> Result<(), Error> {
        let token = self.binding_name()?;
        let name = token.text;
        let length = if kind == Kind::Local && self.take("[") {
            let size = self.advance();
            let n = size
                .text
                .parse::<i32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| size.error("expected positive integer length"))?;
            self.expect("]")?;
            Some(n as usize)
        } else {
            None
        };
        let port_label =
            if matches!(kind, Kind::Input | Kind::Output) && self.peek().text.starts_with('"') {
                let label = self.label()?;
                if label.trim().is_empty() {
                    return Err(token.error("expected a non-empty port label"));
                }
                Some(label)
            } else {
                None
            };
        let control =
            if normalized || (kind == Kind::Parameter && self.peek().text.starts_with('"')) {
                Some(self.control(normalized)?)
            } else {
                None
            };
        let mut initial = 0.0;
        let mut integer = (ty == Type::Int).then_some(0);
        if let Some(c) = &control {
            let value = if self.take("=") {
                Some(if c.is_integer() {
                    self.signed_integer()? as f32
                } else {
                    self.signed_number()?
                })
            } else {
                None
            };
            initial = c.initial(value).map_err(|detail| token.error(&detail))?;
            integer = c.is_integer().then_some(initial as i32);
        } else if matches!(kind, Kind::Input | Kind::Parameter | Kind::Local) && self.take("=") {
            if ty == Type::Int {
                integer = Some(self.signed_integer()?);
            } else {
                initial = self.signed_number()?;
            }
        }
        self.program.bindings.push(Binding {
            name: name.into(),
            port_label,
            kind,
            initial,
            integer,
            table: None,
            control,
            length,
        });
        Ok(())
    }

    fn resolve(&self, token: Token) -> Result<Slot, Error> {
        self.names
            .get(token.text)
            .or_else(|| self.project.globals.get(token.text))
            .copied()
            .ok_or_else(|| token.error("unknown binding"))
    }

    fn emit(&mut self, op: Op) -> Value {
        let id = Value(self.program.ops.len());
        self.program.types.push(self.result_type(&op));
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
        if self.starts_switch() {
            return self.switch_statement(depth);
        }
        if self.take("for") {
            let name = self.peek().text;
            let slot = Slot(self.program.bindings.len());
            self.declare(Kind::Counter, Type::Int, false)?;
            self.expect("in")?;
            self.expect("0")?;
            self.expect("..")?;
            let count = self.advance().integer(false)?;
            self.emit(Op::Loop(slot, count));
            self.block(depth + 1)?;
            self.emit(Op::EndLoop);
            self.names.remove(name);
            return Ok(());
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
        if matches!(target.text, "globalin" | "globalout")
            && self
                .peek()
                .text
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            return Err(target.error("Global Input and Global Output are no longer supported"));
        }
        if self.peek().text == "("
            && let Some(id) = self.function_id(target.text)
        {
            self.call(target, id, 0)?;
            return self.expect(";");
        }
        if self
            .params
            .as_ref()
            .is_some_and(|params| params.contains_key(target.text))
        {
            return Err(target.error("cannot assign to a parameter"));
        }
        if self.project.constants.contains_key(target.text) && !self.names.contains_key(target.text)
        {
            return Err(target.error("cannot assign to a project constant"));
        }
        let slot = self.resolve(target)?;
        if self.program.bindings[slot.0].table.is_some()
            || !matches!(
                self.program.bindings[slot.0].kind,
                Kind::Local
                    | Kind::Output
                    | Kind::Active
                    | Kind::AudioOutLeft
                    | Kind::AudioOutRight
            )
        {
            return Err(target.error("cannot assign to read-only binding"));
        }
        let index = self.index(slot, 0)?;
        let assignment = self.advance();
        let op = match assignment.text {
            "=" => None,
            "+=" => Some(Binary::Add),
            "-=" => Some(Binary::Sub),
            "*=" => Some(Binary::Mul),
            "/=" => Some(Binary::Div),
            _ => return Err(assignment.error("expected assignment")),
        };
        let prior = op.map(|operator| (operator, self.read(slot, index)));
        let mut result = self.expr(1, 0)?;
        self.expect(";")?;
        if let Some((operator, left)) = prior {
            result = self.binary(operator, left, result);
        }
        let ty = self.program.bindings[slot.0].ty();
        if ty == Type::Int && self.ty(result) == Type::Float {
            return Err(assignment.error("use int(...) for float to int conversion"));
        }
        let result = self.cast(result, ty);
        self.emit(match index {
            Some(i) => Op::SetIndex(slot, i, result),
            None => Op::Write(slot, result),
        });
        Ok(())
    }

    fn expr(&mut self, minimum: u8, depth: usize) -> Result<Value, Error> {
        if depth >= 64 {
            return Err(self.peek().error("expression nested too deeply"));
        }
        let token = self.advance();
        let mut left = match token.text {
            name if name.starts_with('$') || voice::transport(name).is_some() => {
                self.builtin_value(token)?
            }
            _ if self.peek().text == "." => {
                let n = self.enum_member(token)?;
                self.emit(Op::Integer(i32::from(n)))
            }
            "(" => {
                let inner = self.expr(1, depth + 1)?;
                self.expect(")")?;
                inner
            }
            "+" => self.expr(7, depth + 1)?,
            "-" if self.peek().text.parse::<u32>() == Ok(i32::MIN.unsigned_abs()) => {
                self.advance();
                self.emit(Op::Integer(i32::MIN))
            }
            "float" | "int" => {
                self.expect("(")?;
                let arg = self.expr(1, depth + 1)?;
                self.expect(")")?;
                self.cast(
                    arg,
                    if token.text == "int" {
                        Type::Int
                    } else {
                        Type::Float
                    },
                )
            }
            "-" | "!" => {
                let op = if token.text == "-" {
                    Unary::Neg
                } else {
                    Unary::Not
                };
                let child = self.expr(7, depth + 1)?;
                self.emit(Op::Unary(op, child))
            }
            name if self.peek().text == "(" && self.active == Some(name) => {
                return Err(token.error("recursive function"));
            }
            name if self.peek().text == "(" && self.direct_function(name).is_some() => {
                self.call(token, self.direct_function(name).unwrap(), depth)?
            }
            "random" | "builtin_random" if self.peek().text == "(" => {
                if self.params.is_some() && !self.in_project {
                    return Err(token.error("random() is not allowed in pure functions"));
                }
                self.expect("(")?;
                self.expect(")")?;
                self.emit(Op::Random)
            }
            "phaseadd" => {
                self.expect("(")?;
                let phase = self.phase(depth)?;
                self.expect(",")?;
                let delta = self.expr(1, depth + 1)?;
                self.expect(")")?;
                let delta = self.cast(delta, Type::Float);
                self.emit(Op::Binary(Binary::PhaseAdd, phase, delta))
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
                self.binary(op, a, b)
            }
            name => {
                let primitive = function(name).or_else(|| {
                    if self.peek().text == "(" {
                        // Keep previously valid variable names and user functions
                        // of any arity. Only an unbound call is a primitive.
                        match name {
                            "round" => Some(Unary::Round),
                            "ceil" => Some(Unary::Ceil),
                            _ => project::unary(name.strip_prefix("builtin_")?),
                        }
                    } else {
                        None
                    }
                });
                if let Some(op) = primitive {
                    self.expect("(")?;
                    let argument = if op.is_phase() {
                        self.phase(depth)?
                    } else {
                        self.expr(1, depth + 1)?
                    };
                    self.expect(")")?;
                    if op == Unary::Round && self.ty(argument) == Type::Int {
                        argument
                    } else {
                        let argument = if op == Unary::Abs || op.is_phase() {
                            argument
                        } else {
                            self.cast(argument, Type::Float)
                        };
                        self.emit(Op::Unary(op, argument))
                    }
                } else if name == "BPM"
                    && !self.params.as_ref().map_or_else(
                        || self.names.contains_key(name),
                        |params| params.contains_key(name),
                    )
                {
                    // This was a legal identifier before the tempo global existed.
                    self.emit(Op::Global(Global::Bpm))
                } else if let Some(g) = global(name) {
                    self.emit(Op::Global(g))
                } else if !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
                    self.emit(Op::Integer(token.integer(false)?))
                } else if let Some(number) = token.number() {
                    self.emit(Op::Literal(number))
                } else if let Some(&id) = self.params.as_ref().and_then(|params| params.get(name)) {
                    self.emit(Op::Parameter(id))
                } else if let Some(c) = self.project.constants.get(name)
                    && !self.names.contains_key(name)
                {
                    self.emit(c.clone())
                } else if self.params.is_some() && !self.in_project {
                    return Err(token.error("unknown function parameter"));
                } else {
                    let slot = self.resolve(token)?;
                    let index = self.index(slot, depth)?;
                    self.read(slot, index)
                }
            }
        };
        while let Some((precedence, op)) = infix(self.peek().text) {
            if precedence < minimum {
                break;
            }
            self.advance();
            let right = self.expr(precedence + 1, depth + 1)?;
            left = self.binary(op, left, right);
        }
        Ok(left)
    }
}

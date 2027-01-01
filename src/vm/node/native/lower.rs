use super::{Entry, Job, Number, Random, Ready, math};
use crate::dsp::{Global, Op, Program, ScriptVisitor, Type};
use cranelift_codegen::ir::{
    AbiParam, InstBuilder, MemFlagsData as Flags, Signature, Value,
    condcodes::IntCC,
    types::{F32, I32, I64},
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module, default_libcall_names};

pub(super) fn global(b: &mut FunctionBuilder<'_>, env: Value, g: Global) -> Value {
    let offset = match g {
        Global::SampleRate => 0,
        Global::SamplePeriod => 4,
        Global::Bpm => 8,
        Global::Pi => return b.ins().f32const(std::f32::consts::PI),
        Global::Tau => return b.ins().f32const(std::f32::consts::TAU),
    };
    b.ins().load(F32, Flags::new(), env, offset)
}

extern "C" fn sample(player: &mut Random) -> f32 {
    player.sample()
}
extern "C" fn read(player: &Random, offset: u32, initial: u32) -> u32 {
    player.project_read(offset as usize, initial)
}
extern "C" fn write(player: &mut Random, offset: u32, bits: u32) {
    player.project_write(offset as usize, bits)
}
extern "C" fn write_accum(player: &mut Random, offset: u32, bits: u32) {
    player.accum_write(offset as usize, bits)
}
pub(super) fn call(
    b: &mut FunctionBuilder<'_>,
    address: *const (),
    args: &[Value],
    ty: Option<cranelift_codegen::ir::Type>,
) -> Option<Value> {
    let mut sig = Signature::new(b.func.signature.call_conv);
    for &arg in args {
        sig.params.push(AbiParam::new(b.func.dfg.value_type(arg)))
    }
    sig.returns.extend(ty.map(AbiParam::new));
    let sig = b.import_signature(sig);
    let addr = b.ins().iconst(I64, address as i64);
    let inst = b.ins().call_indirect(sig, addr, args);
    b.inst_results(inst).first().copied()
}

// Inspect the exponent as integer bits. Floating-point comparisons on
// subnormal operands can themselves invoke a slow processor assist.
fn flush_subnormal(b: &mut FunctionBuilder<'_>, x: Value) -> Value {
    let bits = b.ins().bitcast(I32, Flags::new(), x);
    let exponent = b.ins().band_imm_u(bits, 0x7f80_0000);
    let sign = b.ins().band_imm_s(bits, i64::from(i32::MIN));
    let zero = b.ins().icmp_imm_s(IntCC::Equal, exponent, 0);
    let result = b.ins().select(zero, sign, bits);
    b.ins().bitcast(F32, Flags::new(), result)
}

fn lower(b: &mut FunctionBuilder<'_>, job: &Job, program: &Program) -> Option<()> {
    const _: () = assert!(size_of::<Number>() == 8);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let &[data, player, env] = b.block_params(entry) else {
        return None;
    };
    let ty = |i: usize| match program.bindings[i].ty() {
        Type::Int => I32,
        Type::Float => F32,
    };
    let vars: Vec<_> = job
        .temporary
        .iter()
        .enumerate()
        .map(|(i, temp)| temp.map(|_| b.declare_var(ty(i))))
        .collect();
    // Number has a repr(C,u32) tag and a naturally aligned 32-bit payload.
    // All writes preserve the declared type. Temporaries live in SSA.
    let offset = |i: usize| i32::try_from(job.offsets[i] * 8 + 4).ok();
    let mut values = vec![None; program.ops.len()];
    let mut branches = Vec::new();
    let mut loops = Vec::new();
    let mut budget = 16384usize.checked_sub(program.ops.len())?;
    for (pc, op) in program.ops.iter().enumerate() {
        let result = match *op {
            Op::Random => call(b, sample as *const (), &[player], Some(F32)),
            Op::Read(slot) | Op::Write(slot, _) | Op::Index(slot, _) | Op::SetIndex(slot, _, _) => {
                let i = slot.0;
                let binding = &program.bindings[i];
                let store = match *op {
                    Op::Write(_, v) | Op::SetIndex(_, _, v) => Some(values[v.0]?),
                    _ => None,
                };
                let index = match *op {
                    Op::Index(_, v) | Op::SetIndex(_, v, _) => Some(values[v.0]?),
                    _ => None,
                };
                if let Some(var) = vars[i] {
                    if index.is_some() {
                        return None;
                    }
                    if let Some(x) = store {
                        b.def_var(var, x);
                        None
                    } else {
                        Some(b.use_var(var))
                    }
                } else {
                    let store = if job.flush_subnormals && ty(i) == F32 {
                        store.map(|x| flush_subnormal(b, x))
                    } else {
                        store
                    };
                    // A failed read yields typed zero. A failed store performs no
                    // write (including the project's lazy initialization bit).
                    let mut join = None;
                    if let Some(ix) = index {
                        let inside =
                            b.ins()
                                .icmp_imm_u(IntCC::UnsignedLessThan, ix, binding.length? as i64);
                        let access = b.create_block();
                        let end = b.create_block();
                        if store.is_none() {
                            b.append_block_param(end, ty(i));
                            let zero = if ty(i) == I32 {
                                b.ins().iconst(I32, 0)
                            } else {
                                b.ins().f32const(0.0)
                            };
                            b.ins().brif(inside, access, &[], end, &[zero.into()]);
                        } else {
                            b.ins().brif(inside, access, &[], end, &[]);
                        }
                        b.switch_to_block(access);
                        join = Some(end);
                    }
                    let n = binding.length.unwrap_or(1);
                    let result = if let Some(table) = &binding.table {
                        if store.is_some() || n != table.len() || ty(i) != I32 {
                            return None;
                        }
                        let ptr = b.ins().iconst(I64, table.as_ptr() as i64);
                        let wide = b.ins().uextend(I64, index?);
                        let bytes = b.ins().ishl_imm_u(wide, 1);
                        let addr = b.ins().iadd(ptr, bytes);
                        Some(b.ins().uload16(I32, Flags::new(), addr, 0))
                    } else if let Some(base) = binding.project_offset() {
                        if base.checked_add(n)? > crate::random::PROJECT_WORDS {
                            return None;
                        }
                        let at = if let Some(ix) = index {
                            b.ins().iadd_imm_s(ix, base as i64)
                        } else {
                            b.ins().iconst(I32, base as i64)
                        };
                        if let Some(x) = store {
                            let bits = if ty(i) == F32 {
                                b.ins().bitcast(I32, Flags::new(), x)
                            } else {
                                x
                            };
                            let store = if binding.is_accum() {
                                write_accum
                            } else {
                                write
                            };
                            call(b, store as *const (), &[player, at, bits], None)
                        } else {
                            let init = super::super::bits(super::super::initial(binding));
                            let init = b.ins().iconst(I32, init as i32 as i64);
                            let raw = call(b, read as *const (), &[player, at, init], Some(I32))?;
                            Some(if ty(i) == F32 {
                                b.ins().bitcast(F32, Flags::new(), raw)
                            } else {
                                raw
                            })
                        }
                    } else {
                        if job.offsets[i + 1] - job.offsets[i] < n {
                            return None;
                        }
                        let addr = if let Some(ix) = index {
                            let wide = b.ins().uextend(I64, ix);
                            let bytes = b.ins().ishl_imm_u(wide, 3);
                            b.ins().iadd(data, bytes)
                        } else {
                            data
                        };
                        if let Some(x) = store {
                            b.ins().store(Flags::new(), x, addr, offset(i)?);
                            None
                        } else {
                            Some(b.ins().load(ty(i), Flags::new(), addr, offset(i)?))
                        }
                    };
                    if let Some(end) = join {
                        if let Some(v) = result {
                            b.ins().jump(end, &[v.into()]);
                        } else {
                            b.ins().jump(end, &[]);
                        }
                        b.switch_to_block(end);
                        b.block_params(end).first().copied()
                    } else {
                        result
                    }
                }
            }
            Op::If(test) | Op::LoopGuard(test) => {
                let yes = b.create_block();
                let no = if matches!(op, Op::LoopGuard(_)) {
                    let &(_, end, _, _) = loops.last()?;
                    end
                } else {
                    let no = b.create_block();
                    branches.push(no);
                    no
                };
                let cond = math::truth(b, values[test.0]?);
                b.ins().brif(cond, yes, &[], no, &[]);
                b.switch_to_block(yes);
                None
            }
            Op::Else => {
                let end = b.create_block();
                b.ins().jump(end, &[]);
                b.switch_to_block(branches.pop()?);
                branches.push(end);
                None
            }
            Op::EndIf => {
                let end = branches.pop()?;
                b.ins().jump(end, &[]);
                b.switch_to_block(end);
                None
            }
            Op::Loop(slot, count) => {
                let i = slot.0;
                if job.offsets[i] == job.offsets[i + 1] || ty(i) != I32 {
                    return None;
                }
                let start = b.create_block();
                let end = b.create_block();
                let z = b.ins().iconst(I32, 0);
                if count > 0 {
                    b.ins().store(Flags::new(), z, data, offset(i)?);
                }
                let run = b.ins().iconst(I32, i64::from(count > 0));
                b.ins().brif(run, start, &[], end, &[]);
                loops.push((start, end, offset(i)?, count));
                b.switch_to_block(start);
                None
            }
            Op::EndLoop => {
                let (start, end, off, count) = loops.pop()?;
                let ix = b.ins().load(I32, Flags::new(), data, off);
                let next = b.ins().iadd_imm_s(ix, 1);
                b.ins().store(Flags::new(), next, data, off);
                let again = b
                    .ins()
                    .icmp_imm_s(IntCC::SignedLessThan, next, i64::from(count));
                b.ins().brif(again, start, &[], end, &[]);
                b.switch_to_block(end);
                None
            }
            _ => Some(math::expression(b, op, &values, program, env, &mut budget)?),
        };
        values[pc] = result;
    }
    b.ins().return_(&[]);
    b.seal_all_blocks();
    Some(())
}

// A Cranelift context owns the typed function and its compilation metadata.
type JitNode = cranelift_codegen::Context;

struct ScriptToJitVisitor<'a> {
    job: &'a Job,
    module: &'a JITModule,
}

impl ScriptVisitor for ScriptToJitVisitor<'_> {
    type Output = Result<JitNode, String>;

    fn visit_script(&mut self, program: &Program) -> Self::Output {
        let mut ctx = self.module.make_context();
        ctx.func.signature.params.extend([AbiParam::new(I64); 3]);
        let mut context = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut context);
        lower(&mut b, self.job, program).ok_or("unsupported IR or JIT expansion limit")?;
        b.finalize(self.module.target_config());
        Ok(ctx)
    }
}

trait JitVisitor {
    type Output;
    fn visit_jit(&mut self, node: &mut JitNode) -> Self::Output;
}

struct CompileJitVisitor<'a>(&'a mut JITModule);

impl JitVisitor for CompileJitVisitor<'_> {
    type Output = Result<Entry, String>;

    fn visit_jit(&mut self, node: &mut JitNode) -> Self::Output {
        let module = &mut self.0;
        let id = module
            .declare_function("process", Linkage::Local, &node.func.signature)
            .map_err(|e| e.to_string())?;
        module
            .define_function(id, node)
            .map_err(|e| e.to_string())?;
        module.finalize_definitions().map_err(|e| e.to_string())?;
        let ptr = module.get_finalized_function(id);
        // SAFETY: native C ABI, three pointers, no result. The worker keeps
        // the executable allocation alive for the lifetime of the ticket.
        Ok(unsafe { std::mem::transmute::<*const u8, Entry>(ptr) })
    }
}

pub(super) fn compile(job: &Job, version: u64) -> Result<(JITModule, Ready), String> {
    let builder = JITBuilder::with_flags(
        &[
            ("opt_level", "speed"),
            // Large sets of simultaneously live DSP values can span Windows
            // guard pages. Probe inline without a dependency on a CRT symbol.
            ("enable_probestack", "true"),
            ("probestack_strategy", "inline"),
        ],
        default_libcall_names(),
    )
    .map_err(|e| e.to_string())?;
    let mut module = JITModule::new(builder);
    let mut ctx = ScriptToJitVisitor {
        job,
        module: &module,
    }
    .visit_script(&job.program)?;
    let entry = CompileJitVisitor(&mut module).visit_jit(&mut ctx)?;
    Ok((
        module,
        Ready {
            _tables: job
                .program
                .bindings
                .iter()
                .filter_map(|b| b.table.clone())
                .collect(),
            entry,
            version,
            #[cfg(test)]
            frame_to_fp_offset: ctx
                .compiled_code()
                .unwrap()
                .buffer
                .frame_layout()
                .unwrap()
                .frame_to_fp_offset,
        },
    ))
}

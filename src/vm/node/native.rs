//! Native code lives on one compiler thread. The audio side only observes
//! immutable, published entries. No JITModule crosses a thread boundary.
mod lower;
mod math;
use super::{Globals, Node, Number, Random, Slots};
use crate::dsp::Program;
use cranelift_jit::JITModule;
use lower::global;
use std::{
    cell::Cell,
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

type Entry = unsafe extern "C" fn(*mut Number, *mut Random, *const f32);
struct Ready {
    // Machine code references these allocations even on a cache hit by another program.
    _tables: Vec<Arc<[u16]>>,
    entry: Entry,
    version: u64,
    #[cfg(test)]
    frame_to_fp_offset: u32,
}
type Published = OnceLock<Result<Ready, String>>;
pub(super) struct Ticket(Arc<Published>);
// Offline diagnostics must flag jobs that could not even be queued.
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static VERSION: AtomicU64 = AtomicU64::new(0);
thread_local! {static LIMIT:Cell<u64>=const {Cell::new(u64::MAX)};}

pub fn with_native_buffer<T>(render: impl FnOnce() -> T) -> T {
    scoped(VERSION.load(Ordering::Acquire), render)
}
fn scoped<T>(limit: u64, render: impl FnOnce() -> T) -> T {
    struct Restore(u64);
    impl Drop for Restore {
        fn drop(&mut self) {
            LIMIT.set(self.0);
        }
    }
    let _guard = Restore(LIMIT.replace(limit));
    render()
}

impl Ticket {
    pub(super) fn run(&self, slots: &mut Slots, globals: Globals, random: &mut Random) -> bool {
        let Some(Ok(code)) = self.0.get() else {
            return false;
        };
        if code.version > LIMIT.get() {
            return false;
        }
        let env = [globals.rate, globals.rate.recip(), globals.bpm];
        // SAFETY: this node owns a strong ticket until the call returns. Only
        // the worker frees code, after every ticket is gone. Lowering uses the
        // same typed slot layout as the VM and bounds checks dynamic indexes.
        unsafe { (code.entry)(slots.data.as_mut_ptr(), random, env.as_ptr()) }
        true
    }
}

struct Job {
    flush_subnormals: bool,
    program: Program,
    offsets: Arc<[usize]>,
    temporary: Vec<Option<usize>>,
    target: Weak<Published>,
}
struct Compiler {
    jobs: mpsc::SyncSender<Job>,
    cache: Mutex<HashMap<String, Weak<Published>>>,
}
static COMPILER: OnceLock<Option<Compiler>> = OnceLock::new();
fn start() -> Option<Compiler> {
    if std::env::var_os("SYNTHEN_VM").as_deref() == Some(std::ffi::OsStr::new("1")) {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel::<Job>(256);
    std::thread::Builder::new()
        .name("DSP compiler".into())
        .stack_size(8 << 20)
        .spawn(move || {
            let mut live: Vec<(Weak<Published>, JITModule)> = Vec::new();
            loop {
                let job = rx.recv_timeout(Duration::from_secs(2));
                let mut i = 0;
                while i < live.len() {
                    if live[i].0.upgrade().is_none() {
                        // SAFETY: no caller can still hold or upgrade this ticket.
                        unsafe { live.swap_remove(i).1.free_memory() }
                    } else {
                        i += 1
                    }
                }
                let job = match job {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                };
                if job.target.strong_count() == 0 {
                    continue;
                }
                let version = VERSION.load(Ordering::Relaxed) + 1;
                let result = std::panic::catch_unwind(|| lower::compile(&job, version))
                    .unwrap_or_else(|_| Err("JIT compiler failed".into()));
                let result = result.map(|(module, ready)| {
                    live.push((job.target.clone(), module));
                    ready
                });
                if let Some(target) = job.target.upgrade() {
                    let _ = target.set(result);
                    VERSION.store(version, Ordering::Release);
                }
            }
        })
        .ok()?;
    Some(Compiler {
        jobs: tx,
        cache: Mutex::default(),
    })
}

pub(super) fn request(node: &Node) -> Option<Ticket> {
    let compiler = COMPILER.get_or_init(start).as_ref()?;
    if node.program.ops.len() > 16384 {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    // Debug formatting retains signed zero and includes function bodies,
    // binding types, project offsets and array sizes. Controls remain live.
    let p = &node.program;
    let key = format!(
        "{}/{:?}/{:?}/{:?}/{:?}",
        node.flush_subnormals, p.bindings, p.ops, p.types, p.functions
    );
    let mut cache = compiler.cache.lock().ok()?;
    if let Some(ticket) = cache.get(&key).and_then(Weak::upgrade) {
        return Some(Ticket(ticket));
    }
    cache.retain(|_, t| t.strong_count() > 0);
    let target = Arc::new(OnceLock::new());
    compiler
        .jobs
        .try_send(Job {
            flush_subnormals: node.flush_subnormals,
            program: node.program.clone(),
            offsets: node.offsets.clone(),
            temporary: node.temporary.clone(),
            target: Arc::downgrade(&target),
        })
        .map_err(|_| SKIPPED.fetch_add(1, Ordering::Relaxed))
        .ok()?;
    cache.insert(key, Arc::downgrade(&target));
    Some(Ticket(target))
}

/// Offline diagnostics only. Never called by the audio callback.
pub fn native_ready() -> Result<usize, String> {
    let Some(c) = COMPILER.get().and_then(Option::as_ref) else {
        return Ok(0);
    };
    if SKIPPED.load(Ordering::Relaxed) > 0 {
        return Err("at least one program exceeded JIT budget or queue capacity".into());
    }
    let tickets: Vec<_> = c
        .cache
        .lock()
        .map_err(|_| "JIT cache")?
        .values()
        .filter_map(Weak::upgrade)
        .collect();
    for ticket in &tickets {
        wait(ticket)?;
    }
    Ok(tickets.len())
}

fn wait(ticket: &Published) -> Result<(), String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    while match ticket.get() {
        None => true,
        Some(Ok(code)) => VERSION.load(Ordering::Acquire) < code.version,
        Some(Err(message)) => return Err(message.clone()),
    } {
        if std::time::Instant::now() >= deadline {
            return Err("JIT timeout".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    Ok(())
}

#[cfg(test)]
pub(in crate::vm) fn assert_native(patch: &crate::vm::Patch) {
    if std::env::var("SYNTHEN_VM").as_deref() != Ok("1") {
        for node in &patch.graph.nodes {
            wait(&node.native.as_ref().expect("missing native ticket").0).unwrap();
        }
    }
}

#[cfg(test)]
mod tests;

//! Locally compiled code is immutable. A bounded scratch pool is scoped to
//! that particular revision and drops with it. No world owns a VM.
use crate::{
    Budget, Commands, Fault, Phase, Program,
    host::{self, Host},
    profile,
};
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, ThreadId},
};
use wasmtime::{Config, Engine, Global, InstancePre, Linker, Memory, Module, Store, Trap, TypedFunc, Val};

const DISPATCH: u32 = 512 + 16 * 64;
const CACHE: usize = 16;
/// The native stack a callback may use, counted from the call, so a thread's own size does not move the limit. The
/// thread must have this much left: far less than the smallest a caller has (a main thread's 1 MiB).
const STACK: usize = 128 * 1024;
type Pool = Vec<(ThreadId, u32, Instance)>;

struct Script {
    reads_borrow: bool,
    needs_history: bool,
    reads_history: bool,
    reads_marks: bool,
    reads_bodies: bool,
    callbacks: Callbacks,
    code: InstancePre<Host>,
    image: Vec<u8>,
    globals: Vec<String>,
    pool: Mutex<Pool>,
}

impl Script {
    /// A panic elsewhere cannot leave a half-reset VM here: one that runs is out of the pool.
    fn pool(&self) -> MutexGuard<'_, Pool> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Callbacks {
    contact: bool,
    taken: bool,
    outcome: bool,
    signal: bool,
    team: bool,
    actor: bool,
}

impl fmt::Debug for Script {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("mvs_v1")
    }
}

pub fn compile(bytes: &[u8]) -> Result<Arc<dyn Program>, String> {
    let mut config = Config::new();
    // Naming the target disables host CPU tuning. Use a single baseline on each release platform.
    if cfg!(all(windows, target_env = "msvc", target_arch = "x86_64")) {
        config.target("x86_64-pc-windows-msvc").map_err(|e| format!("{e:#}"))?;
    } else if cfg!(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64")) {
        config.target("x86_64-unknown-linux-gnu").map_err(|e| format!("{e:#}"))?;
    }
    compile_with(bytes, config)
}

pub(crate) fn compile_with(bytes: &[u8], mut config: Config) -> Result<Arc<dyn Program>, String> {
    let globals = profile::check(bytes)?;
    let bad = |e: wasmtime::Error| format!("{e:#}");
    config
        .consume_fuel(true)
        .max_wasm_stack(STACK)
        .cranelift_nan_canonicalization(true)
        .memory_init_cow(false)
        .wasm_backtrace_max_frames(None)
        .wasm_relaxed_simd(false)
        .wasm_simd(false)
        .wasm_memory64(false)
        .wasm_multi_memory(false);
    let engine = Engine::new(&config).map_err(bad)?;
    let module = Module::new(&engine, bytes).map_err(bad)?;
    let mut linker = Linker::new(&engine);
    host::imports(&mut linker).map_err(bad)?;
    let code = linker.instantiate_pre(&module).map_err(bad)?;
    let vm = Instance::new(&code, &globals)?;
    let callbacks = Callbacks {
        contact: vm.contact.is_some(),
        taken: vm.taken.is_some(),
        outcome: vm.outcome.is_some(),
        signal: vm.signal.is_some(),
        team: vm.team.is_some(),
        actor: vm.actor.is_some(),
    };
    let image = vm.memory.data(&vm.store).to_vec();
    let pool = Mutex::new(vec![(thread::current().id(), 0, vm)]);
    let reads_marks = module.imports().any(|i| i.name() == "mark");
    let reads_bodies = module.imports().any(|i| i.name() == "body");
    let reads_borrow = module.imports().any(|i| matches!(i.name(), "donor" | "borrow_move"));
    let reads_history = module.imports().any(|i| i.name() == "history");
    let needs_history = reads_history || module.imports().any(|i| i.name() == "rewind");
    Ok(Arc::new(Script {
        reads_borrow,
        needs_history,
        reads_history,
        reads_bodies,
        reads_marks,
        callbacks,
        code,
        image,
        globals,
        pool,
    }))
}

impl Program for Script {
    fn reads_borrow(&self) -> bool {
        self.reads_borrow
    }
    fn needs_history(&self) -> bool {
        self.needs_history
    }
    fn reads_history(&self) -> bool {
        self.reads_history
    }
    fn reads_bodies(&self) -> bool {
        self.reads_bodies
    }
    fn reads_marks(&self) -> bool {
        self.reads_marks
    }
    fn listens(&self, phase: Phase) -> bool {
        match phase {
            Phase::Actor { .. } => self.callbacks.actor,
            Phase::Signal { .. } => self.callbacks.signal,
            Phase::TeamOutcome { .. } => self.callbacks.team,
            Phase::Contact { .. } => self.callbacks.contact,
            Phase::HitTaken { .. } => self.callbacks.taken,
            Phase::Outcome { .. } => self.callbacks.outcome,
            Phase::BeforeControl { .. } | Phase::HitGiven { .. } => true,
        }
    }
    fn call(&self, owner: u32, phase: Phase, words: &mut [i32], budget: &mut Budget) -> Result<Commands, Fault> {
        self.with_helpers(owner, phase, words, budget, &mut [])
    }

    fn with_helpers(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        slots: &mut [crate::Helper],
    ) -> Result<Commands, Fault> {
        self.with_context(owner, phase, words, budget, slots, None)
    }
    fn with_context(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        slots: &mut [crate::Helper],
        event: Option<crate::Event>,
    ) -> Result<Commands, Fault> {
        self.with_view(owner, phase, words, budget, slots, (event, Default::default()))
    }
    fn with_view(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        slots: &mut [crate::Helper],
        context: (Option<crate::Event>, crate::View),
    ) -> Result<Commands, Fault> {
        let (event, view) = context;
        if words.len() > 1024 {
            return Err(Fault::Invalid("word count"));
        }
        if matches!(phase, Phase::HitGiven{damage}|Phase::HitTaken{damage}|Phase::Contact{damage,..} if !damage.is_finite())
        {
            return Err(Fault::Invalid("damage"));
        }
        let Some(fuel) = budget.fuel.checked_sub(DISPATCH) else {
            budget.fuel = 0;
            return Err(Fault::Overrun);
        };
        budget.fuel = fuel;
        let thread = thread::current().id();
        let cached = {
            let mut pool = self.pool();
            pool.iter().position(|(id, key, _)| *id == thread && *key == owner).map(|i| pool.swap_remove(i).2)
        };
        let mut vm = match cached {
            Some(vm) => vm,
            None => Instance::new(&self.code, &self.globals).map_err(|_| Fault::Unavailable)?,
        };
        // Any internal failure drops this instance. Never cache a partial reset.
        vm.store.data_mut().event = event;
        vm.store.data_mut().view = view;
        let result = vm.invoke(phase, slots, words, budget, &self.image).map_err(|_| Fault::Unavailable)?;
        let mut pool = self.pool();
        if pool.len() >= CACHE {
            pool.remove(0);
        }
        pool.push((thread, owner, vm));
        result
    }
}

struct Instance {
    store: Store<Host>,
    memory: Memory,
    globals: Vec<(Global, Val)>,
    control: TypedFunc<(), ()>,
    hit: TypedFunc<f32, ()>,
    contact: Option<TypedFunc<(i32, i32, f32), ()>>,
    taken: Option<TypedFunc<f32, ()>>,
    team: Option<TypedFunc<(i32, i32, i32), ()>>,
    actor: Option<TypedFunc<(i32, i32, i32, i32), ()>>,
    signal: Option<TypedFunc<(i32, i32), ()>>,
    outcome: Option<TypedFunc<(i32, i32), ()>>,
}
impl Instance {
    fn new(code: &InstancePre<Host>, globals: &[String]) -> Result<Self, String> {
        let mut store = Store::new(code.module().engine(), Host::default());
        // Instantiation is distinct from callback work. No start function.
        store.set_fuel(1_000_000).map_err(|e| e.to_string())?;
        let vm = code.instantiate(&mut store).map_err(|e| format!("instantiate: {e:#}"))?;
        let memory = vm.get_memory(&mut store, "memory").ok_or("missing memory export")?;
        let globals = globals
            .iter()
            .map(|name| {
                let g = vm.get_global(&mut store, name).ok_or("missing global")?;
                Ok::<_, String>((g, g.get(&mut store)))
            })
            .collect::<Result<_, _>>()?;
        let control = vm.get_typed_func(&mut store, "before_control").map_err(|e| format!("before_control: {e:#}"))?;
        let hit = vm.get_typed_func(&mut store, "hit_given").map_err(|e| format!("hit_given: {e:#}"))?;
        let contact = vm
            .get_func(&mut store, "contact")
            .map(|func| func.typed(&store))
            .transpose()
            .map_err(|e| format!("contact: {e}"))?;
        let taken = vm
            .get_func(&mut store, "hit_taken")
            .map(|func| func.typed(&store))
            .transpose()
            .map_err(|e| format!("hit_taken: {e}"))?;
        let outcome = vm
            .get_func(&mut store, "outcome")
            .map(|func| func.typed(&store))
            .transpose()
            .map_err(|e| format!("outcome: {e}"))?;
        let signal = vm
            .get_func(&mut store, "on_signal")
            .map(|func| func.typed::<(i32, i32), ()>(&store))
            .transpose()
            .map_err(|e| format!("on_signal: {e}"))?;
        let team = vm
            .get_func(&mut store, "team_outcome")
            .map(|func| func.typed(&store))
            .transpose()
            .map_err(|e| format!("team_outcome: {e}"))?;
        let actor = vm
            .get_func(&mut store, "on_actor")
            .map(|func| func.typed(&store))
            .transpose()
            .map_err(|e| format!("on_actor: {e}"))?;
        Ok(Self { actor, team, signal, store, memory, globals, control, hit, contact, taken, outcome })
    }

    fn invoke(
        &mut self,
        phase: Phase,
        slots: &mut [crate::Helper],
        words: &mut [i32],
        budget: &mut Budget,
        image: &[u8],
    ) -> wasmtime::Result<Result<Commands, Fault>> {
        let h = self.store.data_mut();
        h.slots.clear();
        h.slots.extend_from_slice(slots);
        h.words.clear();
        h.words.extend_from_slice(words);
        h.commands = Commands::default();
        h.phase = Some(phase);
        h.fault = None;
        h.budget = *budget;
        self.store.set_fuel(u64::from(budget.fuel))?;
        let outcome = match phase {
            Phase::Actor { kind, role, slot, generation } => {
                self.actor.as_ref().map_or(Ok(()), |f| f.call(&mut self.store, (kind, role, slot, generation)))
            }
            Phase::TeamOutcome { defending, result, tick } => self
                .team
                .as_ref()
                .map_or(Ok(()), |f| f.call(&mut self.store, (i32::from(defending), result, tick.cast_signed()))),
            Phase::Signal { kind, id } => self.signal.as_ref().map_or(Ok(()), |f| f.call(&mut self.store, (kind, id))),
            Phase::BeforeControl { .. } => self.control.call(&mut self.store, ()),
            Phase::HitGiven { damage } => self.hit.call(&mut self.store, damage),
            Phase::HitTaken { damage } => self.taken.as_ref().map_or(Ok(()), |f| f.call(&mut self.store, damage)),
            Phase::Contact { defending, projectile, damage } => self
                .contact
                .as_ref()
                .map_or(Ok(()), |f| f.call(&mut self.store, (defending.into(), projectile.into(), damage))),
            Phase::Outcome { defending, result } => {
                self.outcome.as_ref().map_or(Ok(()), |f| f.call(&mut self.store, (defending.into(), result)))
            }
        };
        self.memory.data_mut(&mut self.store).copy_from_slice(image);
        for (global, value) in &self.globals {
            global.set(&mut self.store, *value)?;
        }
        let h = self.store.data();
        *budget = h.budget;
        budget.fuel = self.store.get_fuel()? as u32;
        Ok(match outcome {
            Ok(()) => {
                words.copy_from_slice(&h.words);
                slots.copy_from_slice(&h.slots);
                Ok(h.commands)
            }
            Err(e) => Err(match (h.fault, e.downcast_ref::<Trap>()) {
                (Some(fault), _) => fault,
                (_, Some(Trap::OutOfFuel)) => Fault::Overrun,
                // The native frames can still differ between operating systems. A peer may have
                // completed this call, so handle an exhausted native stack as a local failure.
                (_, Some(Trap::StackOverflow) | None) => Fault::Unavailable,
                (_, Some(_)) => Fault::Trap,
            }),
        })
    }
}

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, ensure, Context as _, Result};
use wasmi::{
    Caller, CompilationMode, Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, WasmParams, WasmResults,
};
use wasmi_wasi::{WasiCtx, WasiCtxBuilder};

use crate::chatbox::{limit_chars, MAX_CODE_BYTES};

const INIT_TIME_LIMIT: Duration = Duration::from_millis(750);
const RUN_TIME_LIMIT: Duration = Duration::from_millis(200);
const INIT_FUEL: u64 = 30_000_000;
const RUN_FUEL: u64 = 3_000_000;
const JS_MEMORY: i32 = 8 * 1024 * 1024;
const JS_STACK: i32 = 256 * 1024;
const WASM_MEMORY: usize = 24 * 1024 * 1024;
const INPUT_CAPACITY: usize = 256;
const WORD_BYTES: usize = size_of::<i32>();

static QUICKJS: LazyLock<Result<Module, wasmi::Error>> = LazyLock::new(|| {
    let mut config = Config::default();
    config.consume_fuel(true);
    config.compilation_mode(CompilationMode::Eager);
    config.set_max_recursion_depth(512);
    config.set_max_stack_height(1024 * 1024);
    Module::new(
        &Engine::new(&config),
        &include_bytes!("../assets/chatbox-editor/quickjs.wasm")[..],
    )
});

pub(crate) struct Script {
    source: Box<str>,
    cached: Mutex<Option<Result<Vm, String>>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_program_reuses_its_function_in_an_isolated_instance() {
        let source = r#"
            let calls = 0;
            function render({ bpm, bpm_history }) {
                return `${++calls}:${bpm}:${bpm_history.join(",")}`;
            }
        "#;
        let first = Script::new(source);
        first.prepare();
        assert_eq!(first.render(80, &[78, 79, 80]).unwrap(), "1:80:78,79,80");
        assert_eq!(first.render(81, &[79, 80, 81]).unwrap(), "2:81:79,80,81");
        assert_eq!(Script::new(source).render(80, &[80]).unwrap(), "1:80:80");
    }

    #[test]
    fn guest_has_no_os_or_application_bindings() {
        let source = r#"
            function render() {
                return [typeof process, typeof require, typeof fetch, typeof WebSocket,
                    typeof Deno, typeof window, typeof ipc, typeof os, typeof std].join(",");
            }
        "#;
        assert_eq!(
            Script::new(source).render(80, &[80]).unwrap(),
            ["undefined"; 9].join(",")
        );
    }

    #[test]
    #[ignore]
    fn measure_default_script() {
        let script = Script::new(include_str!("chatbox_default.js"));
        let start = Instant::now();
        script.prepare();
        let cold = start.elapsed();
        let start = Instant::now();
        for bpm in (75..=175).cycle().take(1000) {
            std::hint::black_box(script.render(bpm, &[bpm - 2, bpm - 1, bpm]).unwrap());
        }
        eprintln!(
            "Cold preparation: {cold:?}. Mean cached call: {:?}.",
            start.elapsed() / 1000
        );
    }
}

impl Script {
    pub(crate) fn new(source: &str) -> Self {
        Self {
            source: source.into(),
            cached: Mutex::new(None),
        }
    }

    pub(crate) fn prepare(&self) {
        if let Ok(mut cached) = self.cached.lock() {
            cached.get_or_insert_with(|| self.compile());
        }
    }

    pub(crate) fn render(&self, bpm: u16, history: &[u16]) -> Result<String> {
        let mut cached = self
            .cached
            .lock()
            .map_err(|_| anyhow!("JavaScript worker failed"))?;
        let vm = cached
            .get_or_insert_with(|| self.compile())
            .as_mut()
            .map_err(|error| anyhow!("{error}"))?;
        let result = vm.render(bpm, history);
        // A Wasm trap can leave the C engine midway through an operation.
        if result
            .as_ref()
            .is_err_and(|error| error.is::<wasmi::Error>())
        {
            *cached = None;
        }
        if result
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<wasmi::Error>())
            .and_then(wasmi::Error::as_trap_code)
            == Some(wasmi::TrapCode::OutOfFuel)
        {
            bail!("JavaScript execution timed out");
        }
        result
    }

    fn compile(&self) -> Result<Vm, String> {
        Vm::new(&self.source).map_err(|error| format!("{error:#}"))
    }
}

struct Host {
    wasi: WasiCtx,
    limits: StoreLimits,
    deadline: Instant,
}

#[derive(serde::Serialize)]
struct Inputs<'a> {
    bpm: u16,
    bpm_history: &'a [u16],
}

struct Vm {
    store: Store<Host>,
    instance: Instance,
    memory: Memory,
    render: i32,
    undefined: i32,
    scratch: i32,
}

impl Vm {
    fn new(source: &str) -> Result<Self> {
        ensure!(
            source.len() <= MAX_CODE_BYTES,
            "JavaScript source exceeds 32 KiB"
        );
        ensure!(
            !source.contains('\0'),
            "JavaScript source contains a null character"
        );
        let module = QUICKJS.as_ref().map_err(|error| anyhow!("{error}"))?;
        let mut linker = Linker::<Host>::new(module.engine());
        // No inherited environment, host paths, streams, or networking.
        wasmi_wasi::add_to_linker(&mut linker, |host| &mut host.wasi)?;
        linker.func_wrap("env", "host_interrupt", |caller: Caller<'_, Host>| {
            i32::from(Instant::now() >= caller.data().deadline)
        })?;
        linker.func_wrap("env", "host_get_timezone_offset", |_: i32, _: i32| 0_i32)?;
        linker.func_wrap("env", "host_module_normalize", |_: i32, _: i32| 0_i32)?;
        linker.func_wrap("env", "host_module_load", |_: i32, _: i32| 0_i32)?;
        linker.func_wrap(
            "env",
            "host_call",
            |_: i32, _: i32, _: i32, _: i32, _: i32| 0_i32,
        )?;
        linker.func_wrap("env", "host_promise_rejection", |_: i32, _: i32, _: i32| {})?;

        let host = Host {
            wasi: WasiCtxBuilder::new().build(),
            limits: StoreLimitsBuilder::new()
                .memory_size(WASM_MEMORY)
                .instances(1)
                .build(),
            deadline: Instant::now() + INIT_TIME_LIMIT,
        };
        let mut store = Store::new(module.engine(), host);
        store.limiter(|host| &mut host.limits);
        store.set_fuel(INIT_FUEL)?;
        let instance = linker.instantiate_and_start(&mut store, module)?;
        let memory = instance
            .get_memory(&store, "memory")
            .context("Missing QuickJS memory")?;
        let mut vm = Self {
            store,
            instance,
            memory,
            render: 0,
            undefined: 0,
            scratch: 0,
        };
        vm.call::<_, ()>("_initialize", ())?;
        ensure!(
            vm.call::<_, i32>("qjs_init", ())? == 0,
            "QuickJS initialization failed"
        );
        vm.call::<_, ()>("qjs_set_memory_limit", JS_MEMORY)?;
        vm.call::<_, ()>("qjs_set_max_stack_size", JS_STACK)?;
        vm.call::<_, ()>("qjs_set_interrupt_handler", 1_i32)?;
        vm.undefined = vm.call("qjs_get_undefined", ())?;
        vm.scratch = vm.call("wasm_malloc", (INPUT_CAPACITY + WORD_BYTES) as i32)?;
        ensure!(vm.scratch > 0, "QuickJS memory allocation failed");
        vm.store.data_mut().deadline = Instant::now() + INIT_TIME_LIMIT;

        // Capture the guest intrinsic before evaluating user code. The function
        // stays in this isolated instance and accepts only a JSON string.
        let script = format!(
            "(function(parse, make) {{ const run = make(); return typeof run === 'function' ? input => run(parse(input)) : undefined; }})(JSON.parse, function() {{\n{source}\n;return typeof render === 'undefined' ? undefined : render;\n}})"
        );
        let code = vm.write(script.as_bytes())?;
        let name = vm.write(b"chatbox.js")?;
        let value = vm.call("qjs_eval", (code, script.len() as i32, name, 0_i32))?;
        vm.call::<_, ()>("wasm_free", name)?;
        vm.call::<_, ()>("wasm_free", code)?;
        vm.check_exception(value)
            .context("Could not initialize JavaScript")?;
        ensure!(
            vm.call::<_, i32>("qjs_is_function", value)? != 0,
            "JavaScript must define render"
        );
        vm.render = value;
        Ok(vm)
    }

    fn render(&mut self, bpm: u16, history: &[u16]) -> Result<String> {
        self.store.set_fuel(RUN_FUEL)?;
        self.store.data_mut().deadline = Instant::now() + RUN_TIME_LIMIT;
        let payload = serde_json::to_vec(&Inputs {
            bpm,
            bpm_history: history,
        })?;
        ensure!(
            payload.len() <= INPUT_CAPACITY,
            "JavaScript input exceeds its sample budget"
        );
        let data = self.scratch + WORD_BYTES as i32;
        self.memory
            .write(&mut self.store, data as usize, &payload)?;
        let arg: i32 = self.call("qjs_new_string", (data, payload.len() as i32))?;
        self.check_exception(arg)?;
        self.memory
            .write(&mut self.store, self.scratch as usize, &arg.to_le_bytes())?;
        let result = self.call(
            "qjs_call",
            (self.render, self.undefined, 1_i32, self.scratch),
        )?;
        self.call::<_, ()>("qjs_free_value", arg)?;
        self.check_exception(result)?;
        let text = if self.call::<_, i32>("qjs_is_string", result)? != 0 {
            self.read_string(result)
        } else {
            Err(anyhow!("JavaScript render must return a string"))
        };
        self.call::<_, ()>("qjs_free_value", result)?;
        text
    }

    fn call<P: WasmParams, R: WasmResults>(&mut self, name: &str, params: P) -> Result<R> {
        let function = self.instance.get_typed_func::<P, R>(&self.store, name)?;
        Ok(function.call(&mut self.store, params)?)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<i32> {
        let ptr: i32 = self.call("wasm_malloc", bytes.len() as i32 + 1)?;
        ensure!(ptr > 0, "QuickJS memory allocation failed");
        self.memory.write(&mut self.store, ptr as usize, bytes)?;
        self.memory
            .write(&mut self.store, ptr as usize + bytes.len(), &[0])?;
        Ok(ptr)
    }

    fn check_exception(&mut self, value: i32) -> Result<()> {
        ensure!(value > 0, "QuickJS memory allocation failed");
        if self.call::<_, i32>("qjs_is_exception", value)? == 0 {
            return Ok(());
        }
        let exception: i32 = self.call("qjs_get_exception", ())?;
        self.call::<_, ()>("qjs_free_value", value)?;
        // A hostile exception can define getters or toString in the guest.
        // Report the error without calling any of them.
        self.call::<_, ()>("qjs_free_value", exception)?;
        if Instant::now() >= self.store.data().deadline {
            bail!("JavaScript execution timed out");
        }
        bail!("JavaScript raised an exception");
    }

    fn read_string(&mut self, value: i32) -> Result<String> {
        let ptr: i32 = self.call("qjs_get_string_len", (value, self.scratch))?;
        ensure!(ptr > 0, "QuickJS could not convert the return value");
        let mut len = [0; WORD_BYTES];
        self.memory
            .read(&self.store, self.scratch as usize, &mut len)?;
        let start = ptr as usize;
        let end = start
            .checked_add(u32::from_le_bytes(len) as usize)
            .context("Invalid QuickJS string length")?;
        let bytes = self
            .memory
            .data(&self.store)
            .get(start..end)
            .context("Invalid QuickJS string")?;
        // Bound the output while reading guest memory, including embedded NULs
        // and lone UTF-16 surrogates encoded by QuickJS as WTF-8.
        let text = limit_chars(bytes.utf8_chunks().flat_map(|chunk| {
            chunk
                .valid()
                .chars()
                .chain((!chunk.invalid().is_empty()).then_some('\u{fffd}'))
        }));
        self.call::<_, ()>("qjs_free_cstring", ptr)?;
        Ok(text)
    }
}

use std::{
    sync::{LazyLock, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{anyhow, bail, ensure, Context as _, Result};
use rosc::{OscMessage, OscType};
use tokio_util::sync::CancellationToken;
use wasmi::{
    Caller, CompilationMode, Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, WasmParams, WasmResults,
};

use super::{chat_message, limit_chars, CHATBOX_INPUT, MAX_CODE_BYTES};
use crate::{config::validate_osc_path_with_language, i18n::Language};

const INIT_TIME_LIMIT: Duration = Duration::from_millis(750);
// Fuel limits guest CPU work. The wall deadline also allows for host scheduling delays.
const RUN_TIME_LIMIT: Duration = Duration::from_millis(750);
const INIT_FUEL: u64 = 30_000_000;
const RUN_FUEL: u64 = 64_000_000;
const JS_MEMORY: i32 = 8 * 1024 * 1024;
const RETAINED_JS_MEMORY_LIMIT: u32 = 6 * 1024 * 1024;
const JS_STACK: i32 = 256 * 1024;
const WASM_MEMORY: usize = 24 * 1024 * 1024;
const INPUT_CAPACITY: usize = 256;
const WORD_BYTES: usize = size_of::<i32>();
const SCRIPT_FILENAME: &str = "chatbox.js";
const MAX_ERROR_BYTES: usize = 16 * 1024;
const MAX_MESSAGES: usize = 32;
const MAX_PARAMS: usize = 32;
const MAX_TEXT_UNITS: usize = 8 * 1024;
const MAX_BATCH_BYTES: usize = 96 * 1024;

#[derive(serde::Serialize)]
pub(crate) struct SyntaxDiagnostic {
    line: usize,
    column: Option<usize>,
    message: String,
}

impl SyntaxDiagnostic {
    pub(crate) fn from_error(error: &anyhow::Error) -> Self {
        let message = format!("{error:#}");
        let location = message.lines().find_map(|line| {
            let (_, location) = line.split_once("chatbox.js:")?;
            let mut numbers = location
                .split(|ch: char| !ch.is_ascii_digit())
                .filter(|part| !part.is_empty());
            let line = numbers.next()?.parse::<usize>().ok()?;
            let column = numbers.next().and_then(|value| value.parse().ok());
            Some((line.max(1), column))
        });
        let (line, column) = location.unwrap_or((1, None));
        Self {
            line,
            column,
            message,
        }
    }
}

static QUICKJS: LazyLock<Result<Sandbox, wasmi::Error>> = LazyLock::new(Sandbox::new);

struct Sandbox {
    module: Module,
    linker: Linker<Host>,
}

impl Sandbox {
    fn new() -> Result<Self, wasmi::Error> {
        let mut config = Config::default();
        config.consume_fuel(true);
        config.compilation_mode(CompilationMode::Eager);
        config.set_max_recursion_depth(512);
        config.set_max_stack_height(1024 * 1024);
        let engine = Engine::new(&config);
        let module = Module::new(
            &engine,
            &include_bytes!("../../assets/chatbox-runtime/quickjs.wasm")[..],
        )?;
        let mut linker = Linker::<Host>::new(&engine);
        link_guest_imports(&mut linker)?;
        Ok(Self { module, linker })
    }
}

pub(crate) struct Script {
    source: Box<str>,
    cached: Mutex<Option<Vm>>,
    failure: OnceLock<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chatbox::DEFAULT_CODE;

    fn run(script: &Script, bpm: u16, history: &[u16]) -> Result<Vec<OscMessage>> {
        script.run(bpm, history, "/avatar/parameters/BPM")
    }

    fn chat_text(script: &Script, bpm: u16, history: &[u16]) -> Result<String> {
        let messages = run(script, bpm, history)?;
        let [message] = &messages[..] else {
            bail!("expected one chat message");
        };
        assert_eq!(message.addr, CHATBOX_INPUT);
        let OscType::String(text) = &message.args[0] else {
            bail!("expected chat text");
        };
        Ok(text.clone())
    }

    #[test]
    fn a_saved_program_reuses_its_function_in_an_isolated_instance() {
        let source = r#"
            let calls = 0;
            function render({ bpm, bpm_history }) {
                return `${++calls}:${bpm}:${bpm_history.join(",")}`;
            }
        "#;
        let first = Script::validate(source).unwrap();
        assert_eq!(
            chat_text(&first, 80, &[78, 79, 80]).unwrap(),
            "1:80:78,79,80"
        );
        assert_eq!(
            chat_text(&first, 81, &[79, 80, 81]).unwrap(),
            "2:81:79,80,81"
        );
        assert_eq!(
            chat_text(&Script::new(source), 80, &[80]).unwrap(),
            "1:80:80"
        );
    }

    #[test]
    fn guest_has_no_os_or_application_bindings() {
        let source = r#"
            function main(ctx) {
                ctx.send_osc({ path: "/sandbox", params: [typeof process, typeof require,
                    typeof fetch, typeof WebSocket, typeof Deno, typeof window, typeof ipc,
                    typeof os, typeof std] });
            }
        "#;
        assert_eq!(
            run(&Script::new(source), 80, &[80]).unwrap()[0].args,
            vec![OscType::String("undefined".into()); 9]
        );
    }

    #[test]
    fn validation_reports_source_location_without_running_top_level_code() {
        assert!(Script::validate("return 1;").is_err());
        let error = Script::validate("function render() {\n  const text = ;\n}")
            .err()
            .unwrap();
        let diagnostic = SyntaxDiagnostic::from_error(&error);
        assert_eq!(diagnostic.line, 2, "{}", diagnostic.message);
        assert!(
            diagnostic.message.contains("SyntaxError"),
            "{}",
            diagnostic.message
        );

        let script =
            Script::validate("throw new Error('top-level error');\nfunction render() {}").unwrap();
        let error = run(&script, 80, &[]).unwrap_err().to_string();
        assert!(error.contains("Error: top-level error"), "{error}");
        assert!(error.contains("chatbox.js:"), "{error}");
    }

    #[test]
    fn render_preserves_error_type_message_and_stack() {
        let script = Script::new(
            "function fail() { throw new RangeError('test range'); }\nfunction render() { fail(); }",
        );
        let error = run(&script, 80, &[]).unwrap_err().to_string();
        assert!(error.contains("RangeError: test range"), "{error}");
        assert!(error.contains("at fail (chatbox.js:"), "{error}");
        let primitive = Script::new("function render() { throw 'plain failure'; }");
        assert_eq!(
            run(&primitive, 80, &[]).unwrap_err().to_string(),
            "plain failure"
        );
    }

    #[test]
    fn repeated_renders_release_transient_allocations() {
        let script = Script::new(
            r#"
            let calls = 0;
            function main(ctx) {
                ctx.send_osc({ path: "/sample", params: [++calls, new ArrayBuffer(1024 * 1024).byteLength] });
            }
        "#,
        );
        for calls in 1..=40 {
            assert_eq!(
                run(&script, 80, &[]).unwrap()[0].args,
                [OscType::Int(calls), OscType::Int(1048576)]
            );
        }
    }

    #[test]
    fn accumulated_script_state_evicts_the_vm_and_pauses_the_script() {
        let script = Script::new(
            r#"
            const history = [];
            function main(ctx) {
                history.push(new ArrayBuffer(1024 * 1024));
                ctx.send_osc({ path: "/sample", params: [history.length] });
            }
        "#,
        );
        for calls in 1..=5 {
            assert_eq!(
                run(&script, 80, &[]).unwrap()[0].args,
                [OscType::Int(calls)]
            );
        }
        let error = run(&script, 80, &[]).unwrap_err();
        assert!(
            error.to_string().contains("retained too much memory"),
            "{error}"
        );
        assert!(script.cached.lock().unwrap().is_none());
        assert!(run(&script, 80, &[]).unwrap().is_empty());
    }

    #[test]
    fn captured_guest_intrinsics_preserve_message_arguments() {
        let script = Script::new(
            r#"
            JSON.stringify = () => "unexpected";
            Object.prototype.toJSON = Array.prototype.toJSON = () => "unexpected";
            Object.defineProperty(Array.prototype, "0", { set() { throw new Error("unexpected"); } });
            function main(ctx) {
                const params = [ctx.bpm, 0.5, true, "label"];
                ctx.send_osc({ path: "/avatar/parameters/Custom", params });
                params[0] = 0;
                ctx.send_osc({ path: "/pulse", params: [] });
            }
        "#,
        );
        let messages = run(&script, 82, &[82]).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].addr, "/avatar/parameters/Custom");
        assert_eq!(
            messages[0].args,
            [
                OscType::Int(82),
                OscType::Float(0.5),
                OscType::Bool(true),
                OscType::String("label".into())
            ]
        );
        assert_eq!(messages[1].addr, "/pulse");
        assert!(messages[1].args.is_empty());
    }

    #[test]
    fn enforces_the_script_contract() {
        let empty = Script::new("function main() {}");
        assert!(run(&empty, 82, &[]).unwrap().is_empty());
        assert!(empty.failure().is_none());
        assert!(Script::validate(" ").is_err());
        for (source, expected) in [
            ("const value = 1;", "must define main"),
            ("async function main() {}", "synchronously"),
            ("function main() { Promise.resolve().then(() => {}); }", "asynchronous jobs"),
            ("function main() { Promise.reject('error'); }", "rejected a promise"),
            ("function main(ctx) { ctx.send_osc({path:'/out', params:[null]}); }", "finite number"),
            ("function main(ctx) { ctx.send_osc({path:'/out', params:[1e100]}); }", "number out of range"),
            ("function main(ctx) { ctx.send_osc({path:'/out', params:['x'.repeat(9000)]}); }", "per-run message or text limit"),
            ("function main(ctx) { ctx.send_osc({path:'/avatar/parameters/BPM', params:[0]}); }", "BPM path is reserved"),
            ("function main(ctx) { for (let i=0; i<33; i++) ctx.send_osc({path:'/out', params:[]}); }", "per-run message or text limit"),
        ] {
            let script = Script::new(source);
            let error = run(&script, 82, &[]).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{source}\n{error:#}");
            assert!(run(&script, 82, &[]).unwrap().is_empty());
        }
    }

    #[test]
    fn limited_wasi_keeps_clock_and_randomness_available() {
        let script = Script::new(
            "function main(ctx) {
            ctx.send_osc({ path: '/ok', params: [Date.now() > 0, Math.random() >= 0] });
        }",
        );
        assert_eq!(
            run(&script, 82, &[]).unwrap()[0].args,
            [OscType::Bool(true), OscType::Bool(true)]
        );
    }

    #[test]
    fn cancelling_a_running_script_releases_its_vm_without_pausing_the_source() {
        let script = Script::validate(
            "function main(ctx) {
                if (ctx.bpm < 70) while (true) {}
                ctx.send_osc({ path: '/ok', params: [ctx.bpm] });
            }",
        )
        .unwrap();
        let cancel = CancellationToken::new();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| script.run_with_cancel(60, &[], "/bpm", cancel.clone()));
            let deadline = Instant::now() + Duration::from_secs(1);
            while script.cached.try_lock().is_ok() {
                assert!(!worker.is_finished() && Instant::now() < deadline);
                std::thread::yield_now();
            }
            cancel.cancel();
            assert!(worker.join().unwrap().unwrap().is_empty());
        });
        assert!(script.cached.lock().unwrap().is_none());
        assert!(script.failure().is_none());
        assert_eq!(run(&script, 82, &[]).unwrap()[0].addr, "/ok");
    }

    #[test]
    #[ignore]
    fn measure_default_script() {
        let start = Instant::now();
        let script = Script::validate(DEFAULT_CODE).unwrap();
        let cold = start.elapsed();
        let start = Instant::now();
        for (index, bpm) in (75..=175).cycle().take(1000).enumerate() {
            let result = run(&script, bpm, &[bpm - 2, bpm - 1, bpm])
                .unwrap_or_else(|error| panic!("run {} failed: {error:#}", index + 1));
            std::hint::black_box(result);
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
            failure: OnceLock::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn validate(source: &str) -> Result<Self> {
        Self::validate_with_cancel(source, CancellationToken::new())
    }

    pub(crate) fn validate_with_cancel(source: &str, cancel: CancellationToken) -> Result<Self> {
        let mut compiled = Vm::compile(source, cancel)?;
        compiled.store.data_mut().cancel = None;
        Ok(Self {
            source: source.into(),
            cached: Mutex::new(Some(compiled)),
            failure: OnceLock::new(),
        })
    }

    pub(crate) fn release_idle_vm(&self) {
        if let Ok(mut cached) = self.cached.try_lock() {
            cached.take();
        }
    }

    pub(crate) fn failure(&self) -> Option<&str> {
        self.failure.get().map(String::as_str)
    }

    pub(crate) fn pause(&self, error: String) {
        let _ = self.failure.set(bound_error_text(error));
    }

    #[cfg(test)]
    pub(crate) fn run(&self, bpm: u16, history: &[u16], bpm_path: &str) -> Result<Vec<OscMessage>> {
        self.run_with_cancel(bpm, history, bpm_path, CancellationToken::new())
    }

    pub(crate) fn run_with_cancel(
        &self,
        bpm: u16,
        history: &[u16],
        bpm_path: &str,
        cancel: CancellationToken,
    ) -> Result<Vec<OscMessage>> {
        let mut cached = self
            .cached
            .lock()
            .map_err(|_| anyhow!("JavaScript worker failed"))?;
        if self.failure().is_some() {
            return Ok(Vec::new());
        }
        let result: Result<_> = (|| {
            ensure!(!cancel.is_cancelled(), "JavaScript execution cancelled");
            let mut vm = match cached.take() {
                Some(vm) => vm,
                None => Vm::compile(&self.source, cancel.clone())?,
            };
            vm.store.data_mut().cancel = Some(cancel.clone());
            vm.start()?;
            ensure!(!cancel.is_cancelled(), "JavaScript execution cancelled");
            let messages = vm.run(bpm, history, bpm_path)?;
            vm.check_retained_memory()?;
            ensure!(
                !vm.store.data().interrupted(),
                "JavaScript execution timed out"
            );
            vm.store.data_mut().cancel = None;
            *cached = Some(vm);
            Ok(messages)
        })();
        if cancel.is_cancelled() {
            cached.take();
            return Ok(Vec::new());
        }
        if let Err(error) = result {
            let error = if error
                .downcast_ref::<wasmi::Error>()
                .and_then(wasmi::Error::as_trap_code)
                == Some(wasmi::TrapCode::OutOfFuel)
            {
                anyhow!("JavaScript execution timed out")
            } else {
                error
            };
            self.pause(format!("{error:#}"));
            return Err(error);
        }
        result
    }
}

struct Host {
    limits: StoreLimits,
    deadline: Instant,
    promise_rejected: bool,
    cancel: Option<CancellationToken>,
}

impl Host {
    fn interrupted(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
            || Instant::now() >= self.deadline
    }
}

fn link_guest_imports(linker: &mut Linker<Host>) -> Result<(), wasmi::Error> {
    const WASI: &str = "wasi_snapshot_preview1";
    const BAD_FD: i32 = 8;
    const FAULT: i32 = 21;
    const INVALID: i32 = 28;
    const IO: i32 = 29;
    static MONOTONIC_ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

    // The bundled module needs a clock and random bytes. Descriptor imports have
    // no backing descriptors, and no filesystem, environment or network imports are linked.
    linker.func_wrap(WASI, "fd_close", |_: i32| BAD_FD)?;
    linker.func_wrap(WASI, "fd_fdstat_get", |_: i32, _: i32| BAD_FD)?;
    linker.func_wrap(WASI, "fd_seek", |_: i32, _: i64, _: i32, _: i32| BAD_FD)?;
    linker.func_wrap(WASI, "fd_write", |_: i32, _: i32, _: i32, _: i32| BAD_FD)?;
    linker.func_wrap(
        WASI,
        "clock_time_get",
        |mut caller: Caller<'_, Host>, id: i32, _: i64, ptr: u32| {
            let elapsed = match id {
                0 => SystemTime::now().duration_since(UNIX_EPOCH).ok(),
                1 => Some(MONOTONIC_ORIGIN.elapsed()),
                _ => return INVALID,
            };
            let Some(nanos) = elapsed.and_then(|duration| u64::try_from(duration.as_nanos()).ok())
            else {
                return IO;
            };
            let Some(memory) = caller
                .get_export("memory")
                .and_then(|export| export.into_memory())
            else {
                return FAULT;
            };
            memory
                .write(&mut caller, ptr as usize, &nanos.to_le_bytes())
                .map_or(FAULT, |()| 0)
        },
    )?;
    linker.func_wrap(
        WASI,
        "random_get",
        |mut caller: Caller<'_, Host>, ptr: u32, len: u32| {
            if len > 4096 {
                return INVALID;
            }
            let Some(memory) = caller
                .get_export("memory")
                .and_then(|export| export.into_memory())
            else {
                return FAULT;
            };
            let start = ptr as usize;
            let Some(bytes) = start
                .checked_add(len as usize)
                .and_then(|end| memory.data_mut(&mut caller).get_mut(start..end))
            else {
                return FAULT;
            };
            getrandom::fill(bytes).map_or(IO, |()| 0)
        },
    )?;
    linker.func_wrap("env", "host_interrupt", |caller: Caller<'_, Host>| {
        i32::from(caller.data().interrupted())
    })?;
    linker.func_wrap("env", "host_get_timezone_offset", |_: i32, _: i32| 0_i32)?;
    linker.func_wrap("env", "host_module_normalize", |_: i32, _: i32| 0_i32)?;
    linker.func_wrap("env", "host_module_load", |_: i32, _: i32| 0_i32)?;
    linker.func_wrap(
        "env",
        "host_call",
        |_: i32, _: i32, _: i32, _: i32, _: i32| 0_i32,
    )?;
    linker.func_wrap(
        "env",
        "host_promise_rejection",
        |mut caller: Caller<'_, Host>, _: i32, _: i32, _: i32| {
            caller.data_mut().promise_rejected = true;
        },
    )?;
    Ok(())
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
    run: i32,
    undefined: i32,
    scratch: i32,
    bytecode: Option<(i32, i32)>,
}

impl Vm {
    fn compile(source: &str, cancel: CancellationToken) -> Result<Self> {
        ensure!(!source.trim().is_empty(), "JavaScript source is empty");
        ensure!(
            source.len() <= MAX_CODE_BYTES,
            "JavaScript source exceeds 32 KiB"
        );
        ensure!(
            !source.contains('\0'),
            "JavaScript source contains a null character"
        );
        ensure!(!cancel.is_cancelled(), "JavaScript compilation cancelled");
        let sandbox = QUICKJS.as_ref().map_err(|error| anyhow!("{error}"))?;
        ensure!(!cancel.is_cancelled(), "JavaScript compilation cancelled");
        let host = Host {
            limits: StoreLimitsBuilder::new()
                .memory_size(WASM_MEMORY)
                .instances(1)
                .build(),
            deadline: Instant::now() + INIT_TIME_LIMIT,
            promise_rejected: false,
            cancel: Some(cancel),
        };
        let mut store = Store::new(sandbox.module.engine(), host);
        store.limiter(|host| &mut host.limits);
        store.set_fuel(INIT_FUEL)?;
        let instance = sandbox
            .linker
            .instantiate_and_start(&mut store, &sandbox.module)?;
        let memory = instance
            .get_memory(&store, "memory")
            .context("Missing QuickJS memory")?;
        let mut vm = Self {
            store,
            instance,
            memory,
            run: 0,
            undefined: 0,
            scratch: 0,
            bytecode: None,
        };
        vm.call::<_, ()>("_initialize", ())?;
        ensure!(
            vm.call::<_, i32>("qjs_init", ())? == 0,
            "QuickJS initialization failed"
        );
        vm.call::<_, ()>("qjs_set_memory_limit", JS_MEMORY)?;
        vm.call::<_, ()>("qjs_set_max_stack_size", JS_STACK)?;
        vm.call::<_, ()>("qjs_set_interrupt_handler", 1_i32)?;
        vm.call::<_, ()>("qjs_set_promise_rejection_handler", 1_i32)?;
        vm.undefined = vm.call("qjs_get_undefined", ())?;
        vm.scratch = vm.call("wasm_malloc", (INPUT_CAPACITY + WORD_BYTES) as i32)?;
        ensure!(vm.scratch > 0, "QuickJS memory allocation failed");
        vm.store.data_mut().deadline = Instant::now() + INIT_TIME_LIMIT;

        // Compile the source as a standalone script. Only bytecode produced by
        // this QuickJS instance is ever passed to the bytecode loader.
        let code = vm.write(source.as_bytes())?;
        let name = vm.write(SCRIPT_FILENAME.as_bytes())?;
        let bytecode: i32 = vm.call(
            "qjs_compile",
            (code, source.len() as i32, name, 0_i32, 1_i32, vm.scratch),
        )?;
        vm.call::<_, ()>("wasm_free", name)?;
        vm.call::<_, ()>("wasm_free", code)?;
        if bytecode == 0 {
            return Err(vm.take_exception()?);
        }
        let mut len = [0; WORD_BYTES];
        vm.memory.read(&vm.store, vm.scratch as usize, &mut len)?;
        vm.bytecode = Some((bytecode, i32::from_le_bytes(len)));
        Ok(vm)
    }

    fn start(&mut self) -> Result<()> {
        let Some((bytecode, len)) = self.bytecode.take() else {
            return Ok(());
        };
        self.store.set_fuel(INIT_FUEL)?;
        self.store.data_mut().deadline = Instant::now() + INIT_TIME_LIMIT;
        let bridge = include_str!("../../assets/chatbox-runtime/bridge.js");
        let bootstrap = format!("{bridge}({MAX_MESSAGES}, {MAX_PARAMS}, {MAX_TEXT_UNITS})");
        let code = self.write(bootstrap.as_bytes())?;
        let name = self.write(b"osc-bridge.js")?;
        let factory: i32 = self.call("qjs_eval", (code, bootstrap.len() as i32, name, 0_i32))?;
        self.call::<_, ()>("wasm_free", name)?;
        self.call::<_, ()>("wasm_free", code)?;
        self.check_exception(factory)?;

        // The bridge captures guest intrinsics before evaluating any user code.
        let value = self.call("qjs_eval_bytecode", (bytecode, len))?;
        self.call::<_, ()>("wasm_free", bytecode)?;
        self.check_exception(value)?;
        self.call::<_, ()>("qjs_free_value", value)?;
        let value = self.call("qjs_call", (factory, self.undefined, 0_i32, 0_i32))?;
        self.call::<_, ()>("qjs_free_value", factory)?;
        self.check_exception(value)?;
        ensure!(
            self.call::<_, i32>("qjs_is_function", value)? != 0,
            "JavaScript must define main(ctx)"
        );
        self.run = value;
        self.check_pending_jobs()?;
        Ok(())
    }

    fn run(&mut self, bpm: u16, history: &[u16], bpm_path: &str) -> Result<Vec<OscMessage>> {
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
        let result = self.call("qjs_call", (self.run, self.undefined, 1_i32, self.scratch))?;
        self.call::<_, ()>("qjs_free_value", arg)?;
        self.check_exception(result)?;
        ensure!(
            self.call::<_, i32>("qjs_is_string", result)? != 0,
            "Invalid JavaScript OSC output"
        );
        let messages = self.read_string(result, |bytes| decode_messages(bytes, bpm_path))?;
        self.call::<_, ()>("qjs_free_value", result)?;
        self.check_pending_jobs()?;
        messages
    }

    fn check_pending_jobs(&mut self) -> Result<()> {
        ensure!(
            !self.store.data().promise_rejected,
            "JavaScript OSC script rejected a promise"
        );
        ensure!(
            self.call::<_, i32>("qjs_is_job_pending", ())? == 0,
            "JavaScript OSC scripts cannot schedule asynchronous jobs"
        );
        Ok(())
    }

    fn check_retained_memory(&mut self) -> Result<()> {
        if self.call::<_, u32>("qjs_get_allocated_size", ())? >= RETAINED_JS_MEMORY_LIMIT {
            self.call::<_, ()>("qjs_run_gc", ())?;
            ensure!(
                self.call::<_, u32>("qjs_get_allocated_size", ())? < RETAINED_JS_MEMORY_LIMIT,
                "JavaScript script retained too much memory"
            );
        }
        Ok(())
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
        self.call::<_, ()>("qjs_free_value", value)?;
        Err(self.take_exception()?)
    }

    fn take_exception(&mut self) -> Result<anyhow::Error> {
        let exception: i32 = self.call("qjs_get_exception", ())?;
        ensure!(exception != 0, "JavaScript raised an exception");
        let expired = self.store.data().interrupted();
        // Error access stays inside the guest and its original fuel and
        // deadline, including if a script supplies a getter or Proxy.
        let description = if expired {
            Ok(String::new())
        } else {
            self.describe_exception(exception)
        };
        self.call::<_, ()>("qjs_free_value", exception)?;
        if self.store.data().interrupted() {
            return Ok(anyhow!("JavaScript execution timed out"));
        }
        match description {
            Ok(text) if !text.is_empty() => Ok(anyhow!("{}", bound_error_text(text))),
            Err(error) if error.is::<wasmi::Error>() => Err(error),
            _ => Ok(anyhow!("JavaScript raised an exception")),
        }
    }

    fn describe_exception(&mut self, exception: i32) -> Result<String> {
        if self.call::<_, i32>("qjs_is_error", exception)? == 0 {
            return self.read_string(exception, error_text);
        }
        let name = self.error_property(exception, b"name")?;
        let message = self.error_property(exception, b"message")?;
        let stack = self.error_property(exception, b"stack")?;
        let heading = match (name.is_empty(), message.is_empty()) {
            (_, true) => name,
            (true, false) => message,
            (false, false) => format!("{name}: {message}"),
        };
        if heading.is_empty() || stack.trim_start().starts_with(&heading) {
            Ok(stack)
        } else if stack.is_empty() {
            Ok(heading)
        } else {
            Ok(format!("{heading}\n{}", stack.trim_end()))
        }
    }

    fn error_property(&mut self, exception: i32, key: &[u8]) -> Result<String> {
        let key = self.write(key)?;
        let value: i32 = self.call("qjs_get_prop_string", (exception, key))?;
        self.call::<_, ()>("wasm_free", key)?;
        ensure!(value != 0, "Could not inspect JavaScript error");
        let text = if self.call::<_, i32>("qjs_is_string", value)? != 0 {
            self.read_string(value, error_text)
        } else {
            Ok(String::new())
        };
        self.call::<_, ()>("qjs_free_value", value)?;
        text
    }

    fn read_string<T>(&mut self, value: i32, decode: impl FnOnce(&[u8]) -> T) -> Result<T> {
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
        let text = decode(bytes);
        self.call::<_, ()>("qjs_free_cstring", ptr)?;
        Ok(text)
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptMessage {
    path: String,
    params: Vec<ScriptParam>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ScriptParam {
    String(String),
    Bool(bool),
    Number(f64),
}

fn decode_messages(bytes: &[u8], bpm_path: &str) -> Result<Vec<OscMessage>> {
    ensure!(
        bytes.len() <= MAX_BATCH_BYTES,
        "JavaScript OSC output exceeds the batch limit"
    );
    if let Some(text) = bytes.strip_prefix(b"L") {
        ensure!(
            CHATBOX_INPUT != bpm_path,
            "The configured BPM path is reserved: {bpm_path}"
        );
        let text = limit_chars(text.utf8_chunks().flat_map(|chunk| {
            chunk
                .valid()
                .chars()
                .chain((!chunk.invalid().is_empty()).then_some('\u{fffd}'))
        }));
        return Ok(vec![chat_message(text)]);
    }
    let messages: Vec<ScriptMessage> =
        serde_json::from_slice(bytes).context("Invalid JavaScript OSC output")?;
    ensure!(
        messages.len() <= MAX_MESSAGES,
        "Too many OSC messages in one run"
    );
    let mut text_units = 0;
    messages
        .into_iter()
        .enumerate()
        .map(|(index, message)| {
            text_units += message.path.encode_utf16().count();
            for param in &message.params {
                if let ScriptParam::String(text) = param {
                    text_units += text.encode_utf16().count();
                }
            }
            ensure!(
                text_units <= MAX_TEXT_UNITS,
                "OSC output exceeds the per-run text limit"
            );
            message
                .into_osc(bpm_path)
                .with_context(|| format!("Invalid OSC message {}", index + 1))
        })
        .collect()
}

impl ScriptMessage {
    fn into_osc(self, bpm_path: &str) -> Result<OscMessage> {
        let path = self.path;
        validate_osc_path_with_language(&path, Language::En).map_err(|error| anyhow!("{error}"))?;
        ensure!(
            path != bpm_path,
            "The configured BPM path is reserved: {bpm_path}"
        );
        ensure!(
            self.params.len() <= MAX_PARAMS,
            "Too many OSC parameters for {path}"
        );
        let args = self
            .params
            .into_iter()
            .enumerate()
            .map(|(index, value)| match value {
                ScriptParam::String(text) if path == CHATBOX_INPUT && index == 0 => {
                    Ok(OscType::String(limit_chars(text.chars())))
                }
                ScriptParam::String(text) => {
                    ensure!(
                        !text.contains('\0'),
                        "OSC strings cannot contain a null character ({path}, parameter {})",
                        index + 1
                    );
                    Ok(OscType::String(text))
                }
                ScriptParam::Bool(value) => Ok(OscType::Bool(value)),
                ScriptParam::Number(value)
                    if value.fract() == 0.0
                        && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value) =>
                {
                    Ok(OscType::Int(value as i32))
                }
                ScriptParam::Number(value)
                    if (f64::from(f32::MIN)..=f64::from(f32::MAX)).contains(&value) =>
                {
                    Ok(OscType::Float(value as f32))
                }
                ScriptParam::Number(_) => {
                    bail!("OSC number out of range ({path}, parameter {})", index + 1)
                }
            })
            .collect::<Result<_>>()?;
        Ok(OscMessage { addr: path, args })
    }
}

fn error_text(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_ERROR_BYTES)]).into_owned();
    if bytes.len() > MAX_ERROR_BYTES {
        text.push('…');
    }
    text
}

fn bound_error_text(mut text: String) -> String {
    if text.len() > MAX_ERROR_BYTES {
        let mut end = MAX_ERROR_BYTES - '…'.len_utf8();
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

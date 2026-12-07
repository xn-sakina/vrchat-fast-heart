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
const RETAINED_JS_MEMORY_LIMIT: u32 = 6 * 1024 * 1024;
const JS_STACK: i32 = 256 * 1024;
const WASM_MEMORY: usize = 24 * 1024 * 1024;
const INPUT_CAPACITY: usize = 256;
const WORD_BYTES: usize = size_of::<i32>();
const SCRIPT_FILENAME: &str = "chatbox.js";
const MAX_ERROR_BYTES: usize = 64 * 1024;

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
            Some((line.saturating_sub(1).max(1), column))
        });
        let (line, column) = location.unwrap_or((1, None));
        Self {
            line,
            column,
            message,
        }
    }
}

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
    fn validation_reports_source_location_without_running_top_level_code() {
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
        let error = script.render(80, &[]).unwrap_err().to_string();
        assert!(error.contains("Error: top-level error"), "{error}");
        assert!(error.contains("chatbox.js:"), "{error}");
    }

    #[test]
    fn render_preserves_error_type_message_and_stack() {
        let script = Script::new(
            "function fail() { throw new RangeError('test range'); }\nfunction render() { fail(); }",
        );
        let error = script.render(80, &[]).unwrap_err().to_string();
        assert!(error.contains("RangeError: test range"), "{error}");
        assert!(error.contains("at fail (chatbox.js:"), "{error}");
        let primitive = Script::new("function render() { throw 'plain failure'; }");
        assert_eq!(
            primitive.render(80, &[]).unwrap_err().to_string(),
            "plain failure"
        );
    }

    #[test]
    fn repeated_renders_release_transient_allocations() {
        let script = Script::new(
            r#"
            let calls = 0;
            function render() {
                return ++calls + ":" + new ArrayBuffer(1024 * 1024).byteLength;
            }
        "#,
        );
        for calls in 1..=40 {
            assert_eq!(script.render(80, &[]).unwrap(), format!("{calls}:1048576"));
        }
    }

    #[test]
    fn accumulated_script_state_evicts_the_vm_and_allows_the_next_render() {
        let script = Script::new(
            r#"
            const history = [];
            function render() {
                history.push(new ArrayBuffer(1024 * 1024));
                return String(history.length);
            }
        "#,
        );
        for calls in 1..=5 {
            assert_eq!(script.render(80, &[]).unwrap(), calls.to_string());
        }
        let error = script.render(80, &[]).unwrap_err();
        assert!(
            error.to_string().contains("retained too much memory"),
            "{error}"
        );
        assert_eq!(script.render(80, &[]).unwrap(), "1");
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

    pub(crate) fn validate(source: &str) -> Result<Self> {
        let compiled = Vm::compile(source)?;
        Ok(Self {
            source: source.into(),
            cached: Mutex::new(Some(Ok(compiled))),
        })
    }

    pub(crate) fn prepare(&self) {
        if let Ok(mut cached) = self.cached.lock() {
            let _ = self.prepare_cached(&mut cached);
        }
    }

    pub(crate) fn render(&self, bpm: u16, history: &[u16]) -> Result<String> {
        let mut cached = self
            .cached
            .lock()
            .map_err(|_| anyhow!("JavaScript worker failed"))?;
        let vm = self.prepare_cached(&mut cached)?;
        let result = vm.render(bpm, history);
        // A trap can leave the engine midway through an operation.
        let trapped = result
            .as_ref()
            .is_err_and(|error| error.is::<wasmi::Error>());
        let memory = if trapped {
            Ok(())
        } else {
            vm.check_retained_memory()
        };
        if trapped || memory.is_err() {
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
        memory?;
        result
    }

    fn prepare_cached<'a>(&self, cached: &'a mut Option<Result<Vm, String>>) -> Result<&'a mut Vm> {
        let program = cached
            .get_or_insert_with(|| Vm::compile(&self.source).map_err(|error| format!("{error:#}")));
        if let Ok(vm) = program {
            if let Err(error) = vm.start() {
                *program = Err(format!("{error:#}"));
            }
        }
        program.as_mut().map_err(|error| anyhow!("{error}"))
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
    bytecode: Option<(i32, i32)>,
}

impl Vm {
    fn compile(source: &str) -> Result<Self> {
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
        let name = vm.write(SCRIPT_FILENAME.as_bytes())?;
        let bytecode: i32 = vm.call(
            "qjs_compile",
            (code, script.len() as i32, name, 0_i32, 1_i32, vm.scratch),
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
        let value = self.call("qjs_eval_bytecode", (bytecode, len))?;
        self.call::<_, ()>("wasm_free", bytecode)?;
        self.check_exception(value)?;
        ensure!(
            self.call::<_, i32>("qjs_is_function", value)? != 0,
            "JavaScript must define render"
        );
        self.render = value;
        Ok(())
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
            self.read_string(result, |bytes| {
                limit_chars(bytes.utf8_chunks().flat_map(|chunk| {
                    chunk
                        .valid()
                        .chars()
                        .chain((!chunk.invalid().is_empty()).then_some('\u{fffd}'))
                }))
            })
        } else {
            Err(anyhow!("JavaScript render must return a string"))
        };
        self.call::<_, ()>("qjs_free_value", result)?;
        text
    }

    fn check_retained_memory(&mut self) -> Result<()> {
        if self.call::<_, u32>("qjs_get_allocated_size", ())? >= RETAINED_JS_MEMORY_LIMIT {
            self.call::<_, ()>("qjs_run_gc", ())?;
            ensure!(
                self.call::<_, u32>("qjs_get_allocated_size", ())? < RETAINED_JS_MEMORY_LIMIT,
                "JavaScript template retained too much memory"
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
        let expired = Instant::now() >= self.store.data().deadline;
        // Error access stays inside the guest and its original fuel and
        // deadline, including if a script supplies a getter or Proxy.
        let description = if expired {
            Ok(String::new())
        } else {
            self.describe_exception(exception)
        };
        self.call::<_, ()>("qjs_free_value", exception)?;
        if Instant::now() >= self.store.data().deadline {
            return Ok(anyhow!("JavaScript execution timed out"));
        }
        match description {
            Ok(text) if !text.is_empty() => Ok(anyhow!("{text}")),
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

    fn read_string(&mut self, value: i32, decode: impl FnOnce(&[u8]) -> String) -> Result<String> {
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

fn error_text(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_ERROR_BYTES)]).into_owned();
    if bytes.len() > MAX_ERROR_BYTES {
        text.push('…');
    }
    text
}

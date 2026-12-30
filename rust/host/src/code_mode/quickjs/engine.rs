//! The blocking worker owns all guest handles. Only the tool channel crosses threads.
use super::{
    CodeModeError, CodeModeRequest, CodeModeRunResult,
    bridge::{Port, Queue},
};
use crate::{
    code_mode::DroppedLogs,
    core::code_mode::quickjs::{GuestStage, STACK_BYTES},
};
use rquickjs::{Context, Ctx, Error, Function, Runtime, Value};
use std::{
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, CodeModeError>;
#[derive(Default)]
struct Console {
    entries: Vec<String>,
    used: u64,
    dropped: Option<DroppedLogs>,
}
impl Console {
    fn capture(&mut self, line: String, limit: u64) {
        let bytes = u64::try_from(line.len()).unwrap_or(u64::MAX);
        let next = self.used.saturating_add(bytes.max(1));
        if next <= limit {
            self.entries.push(line);
            self.used = next;
        } else {
            let drop = self.dropped.get_or_insert(DroppedLogs { entries: 0, bytes: 0 });
            drop.bytes = drop.bytes.saturating_add(bytes);
            drop.entries = drop.entries.saturating_add(1);
        }
    }
    fn publish(self, output: Result<serde_json::Value>) -> CodeModeRunResult {
        let mut run = match output {
            Ok(value) => CodeModeRunResult::success(value),
            Err(error) => CodeModeRunResult::error(error),
        };
        run.logs = self.entries;
        run.logs_dropped = self.dropped;
        run
    }
}

#[derive(Clone)]
pub(super) struct Transcript(Arc<Mutex<Option<Console>>>);
impl Default for Transcript {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Some(Console::default()))))
    }
}

impl Transcript {
    fn capture(&self, line: String, limit: u64) {
        let mut guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(logs) = guard.as_mut() {
            logs.capture(line, limit);
        }
    }
    pub(super) fn publish(&self, output: Result<serde_json::Value>) -> CodeModeRunResult {
        let logs = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        logs.unwrap_or_default().publish(output)
    }
}

pub(super) fn run(
    request: &CodeModeRequest,
    program: &str,
    port: Rc<Port>,
    logs: Transcript,
) -> Result<serde_json::Value> {
    let runtime = Runtime::new().map_err(startup)?;
    runtime.set_max_stack_size(STACK_BYTES);
    let heap = usize::try_from(request.limits.memory_bytes).unwrap_or(usize::MAX);
    runtime.set_memory_limit(heap);
    let context = Context::full(&runtime).map_err(startup)?;
    let budget = Duration::from_millis(request.limits.cpu_ms.into());
    let start = Instant::now();
    let timer = port.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || timer.interrupt(start, budget))));
    context.with(|ctx| {
        let queue = Queue::install(&ctx, port.clone()).map_err(startup)?;
        let api = port.mode().prelude();
        install(&ctx, request, port, logs).map_err(startup)?;
        let setup = |code: &str| evaluate(&ctx, &queue, code, GuestStage::Setup);
        let value = setup(&api)
            .and_then(|_| setup(request.prelude.as_deref().unwrap_or_default()))
            .and_then(|_| evaluate(&ctx, &queue, program, GuestStage::Program));
        queue.project();
        project(&ctx, value?, request.limits.max_result_bytes)
    })
}

fn install(ctx: &Ctx<'_>, request: &CodeModeRequest, port: Rc<Port>, logs: Transcript) -> rquickjs::Result<()> {
    let limit = request.limits.max_log_bytes;
    let print = Function::new(ctx.clone(), move |encoded: String| {
        if !port.projecting()
            && let Ok(line) = serde_json::from_str::<String>(&encoded)
        {
            logs.capture(line, limit);
        }
    })?;
    ctx.globals().set("__log", print)?;
    ctx.globals()
        .set("__catalog", serde_json::json!(request.catalog).to_string())
}

fn evaluate<'js>(ctx: &Ctx<'js>, queue: &Queue<'js>, source: &str, stage: GuestStage) -> Result<Value<'js>> {
    let failed = |error| exception(ctx, error, stage);
    let program: Value = ctx.eval(source).map_err(failed)?;
    if stage == GuestStage::Setup {
        ctx.drain_jobs()
            .map_err(|_| CodeModeError::new("PRELUDE_FAILED", "prelude job failed"))?;
    }
    let Some(promise) = program.as_promise() else {
        return Ok(program);
    };
    loop {
        match promise.finish::<Value>() {
            Ok(value) => return Ok(value),
            Err(Error::WouldBlock) => {
                if !queue.next(ctx).map_err(failed)? {
                    return Err(stage.pending());
                }
            }
            Err(error) => return Err(failed(error)),
        }
    }
}

fn project<'js>(ctx: &Ctx<'js>, value: Value<'js>, limit: u64) -> Result<serde_json::Value> {
    if value.is_undefined() {
        return Err(CodeModeError::new(
            "PROGRAM_NO_RESULT",
            "PROGRAM_NO_RESULT: End with return <json>",
        ));
    }
    let failed = |error| exception(ctx, error, GuestStage::Projection);
    let encode: Function = ctx.eval("__encodeArguments").map_err(failed)?;
    let encoded: String = encode.call((value, limit, "NON_JSON_VALUE")).map_err(failed)?;
    if u64::try_from(encoded.len()).is_ok_and(|size| size > limit) {
        return Err(CodeModeError::new(
            "PROGRAM_PROJECTION_TOO_LARGE",
            format!("result exceeds {limit} bytes"),
        ));
    }
    serde_json::from_str(&encoded).map_err(|_| CodeModeError::new("NON_JSON_VALUE", "result is not JSON"))
}

fn startup(error: Error) -> CodeModeError {
    CodeModeError::new("EXECUTOR_FAILED", error.to_string())
}

fn exception(ctx: &Ctx<'_>, error: Error, stage: GuestStage) -> CodeModeError {
    let value = ctx.catch();
    let field = |key: &str| value.as_object().and_then(|o| o.get::<_, String>(key).ok());
    let text = field("message")
        .or_else(|| value.as_string()?.to_string().ok())
        .unwrap_or_else(|| error.to_string());
    // QuickJS-NG reports exhausted interpreter stack as a RangeError. The worker engine
    // reports "stack overflow". Preserve ordinary throws with the same message.
    let text = if text == "Maximum call stack size exceeded"
        && field("name").as_deref() == Some("RangeError")
        && field("stack").is_some_and(|stack| stack.lines().take(8).count() == 8)
    {
        "stack overflow".into()
    } else {
        text
    };
    let code = if stage == GuestStage::Projection {
        stage.code(&text)
    } else {
        stage.code(&field("code").unwrap_or_default())
    };
    CodeModeError::new(code, text.chars().take(512).collect::<String>())
}

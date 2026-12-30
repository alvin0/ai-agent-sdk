//! A native QuickJS string search can outlive the VM's bytecode interrupt.
//! Give each long search its own test process so no runaway thread survives a case.
use ai_agent_sdk::{
    Cancel,
    code_mode::{
        CodeModeBridge, CodeModeExecutor, CodeModeLimits, CodeModeRequest, CodeModeRunResult, CodeModeTool,
        ProgramInvocation, QuickJsCodeExecutor, QuickJsMode, QuickJsWorkerEvent,
    },
};
use serde_json::{Value, json};
use std::{
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const CASE: &str = "SDK_QUICKJS_DEADLINE_CASE";
const TOLERANCE: Duration = Duration::from_millis(500);
const GRACE: Duration = QuickJsCodeExecutor::STOP_GRACE;

struct Capture {
    vm: QuickJsCodeExecutor,
    limits: CodeModeLimits,
    cancel: bool,
    record: mpsc::Sender<Value>,
}

impl CodeModeExecutor for Capture {
    async fn execute(&self, mut request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        request.limits = self.limits;
        request.signal = Cancel::new();
        if self.cancel {
            let signal = request.signal.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(200)).await;
                signal.cancel("stop");
            });
        }
        let output = self.vm.execute(request, bridge).await;
        let mut record = json!({"logs":output.logs});
        if let Some(map) = record.as_object_mut() {
            if let Some(error) = &output.error {
                map.insert("error".into(), json!(error));
            }
            if let Some(dropped) = &output.logs_dropped {
                map.insert("logsDropped".into(), json!(dropped));
            }
            if let Some(result) = &output.result {
                map.insert("result".into(), result.clone());
            }
        }
        let _saved = self.record.send(record);
        output
    }
}

struct Example {
    mode: QuickJsMode,
    code: String,
    limits: CodeModeLimits,
    cancel: bool,
    prelude: Option<String>,
}

impl Example {
    fn read(input: &Value) -> Test<Self> {
        let mode = match input.get("mode").and_then(Value::as_str) {
            Some("sync") => QuickJsMode::Sync,
            Some("async") => QuickJsMode::Async,
            _ => return Err("mode".into()),
        };
        Ok(Self {
            mode,
            code: input.get("code").and_then(Value::as_str).ok_or("code")?.into(),
            limits: serde_json::from_value(input.get("limits").ok_or("limits")?.clone())?,
            cancel: input.get("cancel") == Some(&json!(true)),
            prelude: None,
        })
    }

    fn run(&self, observer: mpsc::Sender<QuickJsWorkerEvent>) -> Test<Value> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
        let vm = QuickJsCodeExecutor::default().mode(self.mode).observer(move |event| {
            let _sent = observer.send(event);
        });
        let (record, rx) = mpsc::channel();
        let executor = Capture {
            vm,
            record,
            limits: self.limits,
            cancel: self.cancel,
        };
        let mut builder = CodeModeTool::builder(executor, 1);
        if let Some(prelude) = &self.prelude {
            builder = builder.prelude(prelude);
        }
        let program = builder.build()?;
        let start = Instant::now();
        let run = runtime.block_on(program.run(ProgramInvocation::new("case", &self.code, Cancel::new())));
        let elapsed = start.elapsed();
        let stop = Instant::now();
        drop(runtime);
        assert!(
            stop.elapsed() <= TOLERANCE,
            "runtime shutdown took {:?}",
            stop.elapsed()
        );
        let ms = if self.cancel { 200 } else { self.limits.wall_ms };
        assert!(
            elapsed <= Duration::from_millis(ms.into()) + GRACE + TOLERANCE,
            "worker stalled for {elapsed:?}"
        );
        let value = rx.try_recv()?;
        let failure = run.err();
        assert_eq!(
            value.pointer("/error/code").and_then(Value::as_str),
            failure.as_ref().map(|e| e.code.as_str())
        );
        Ok(value)
    }
}

fn isolate(name: &str, index: usize) -> Test {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", name, "--nocapture"])
        // Only the parent harness should print test summaries to Cargo.
        .stdout(Stdio::piped())
        .env(CASE, index.to_string())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let output = String::from_utf8(child.wait_with_output()?.stdout)?;
            assert!(status.success(), "child {index} failed\n{output}");
            assert!(
                output.contains(&format!("test {name} ... ok")),
                "child {index} did not run\n{output}"
            );
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(4) {
            child.kill()?;
            child.wait()?;
            return Err(format!("worker kept child {index} alive after deadline").into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn cases() -> serde_json::Result<Vec<Value>> {
    serde_json::from_str(include_str!("quickjs_deadlines.json"))
}

#[test]
fn native_search_stops_waiting_on_deadline_or_cancel_and_shutdown() -> Test {
    let cases = cases()?;
    assert_eq!(cases.len(), 8);
    if let Ok(index) = std::env::var(CASE) {
        let input = cases.get(index.parse::<usize>()?).ok_or("case")?;
        let example = Example::read(input)?;
        let (tx, rx) = mpsc::channel();
        let value = example.run(tx)?;
        assert_eq!(Some(&value), input.get("output"));
        assert_eq!(rx.try_recv()?, QuickJsWorkerEvent::Started);
        assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Detached);
        assert_eq!(QuickJsCodeExecutor::detached_workers(), 1);
        return Ok(());
    }
    for index in 0..cases.len() {
        isolate("native_search_stops_waiting_on_deadline_or_cancel_and_shutdown", index)?;
    }
    Ok(())
}

#[test]
fn a_late_worker_releases_its_slot_and_only_then_reports_exit() -> Test {
    use std::num::NonZeroUsize;
    QuickJsCodeExecutor::set_detached_worker_limit(NonZeroUsize::MIN);
    let inputs = cases()?;
    let mut example = Example::read(inputs.first().ok_or("input")?)?;
    example.code = "return 'a'.repeat(1<<19).indexOf('a'.repeat(1<<18)+'b')".into();
    let (tx, rx) = mpsc::channel();
    let output = example.run(tx.clone())?;
    assert_eq!(output.pointer("/error/code"), Some(&json!("PROGRAM_DEADLINE")));
    assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Started);
    assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Detached);
    assert_eq!(QuickJsCodeExecutor::detached_workers(), 1);
    example.mode = QuickJsMode::Sync;
    example.code = "return 7".into();
    let denied = example.run(tx.clone())?;
    assert_eq!(denied.pointer("/error/code"), Some(&json!("QUICKJS_WORKER_LIMIT")));
    assert_eq!(rx.recv_timeout(Duration::from_secs(8))?, QuickJsWorkerEvent::Exited);
    assert_eq!(QuickJsCodeExecutor::detached_workers(), 0);
    let admitted = example.run(tx)?;
    assert_eq!(admitted.get("result"), Some(&json!(7)));
    assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Started);
    assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Exited);
    Ok(())
}

#[test]
fn deadlines_cover_prelude_and_projection_in_both_modes() -> Test {
    if let Ok(index) = std::env::var(CASE) {
        let index = index.parse::<usize>()?;
        let records = cases()?;
        let mut example = Example::read(records.first().ok_or("example")?)?;
        let search = "'a'.repeat(1<<23).indexOf('a'.repeat(1<<22)+'b')";
        if index >= 2 {
            example.mode = QuickJsMode::Sync;
        }
        if index.is_multiple_of(2) {
            example.code = "return 1".into();
            example.prelude = Some(search.into());
        } else {
            example.code = format!("return new Proxy({{}}, {{ ownKeys() {{ {search}; return [] }} }})");
        }
        let (tx, rx) = mpsc::channel();
        let output = example.run(tx)?;
        assert_eq!(output.pointer("/error/code"), Some(&json!("PROGRAM_DEADLINE")));
        assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Started);
        assert_eq!(rx.recv_timeout(TOLERANCE)?, QuickJsWorkerEvent::Detached);
        return Ok(());
    }
    for index in 0..4 {
        isolate("deadlines_cover_prelude_and_projection_in_both_modes", index)?;
    }
    Ok(())
}

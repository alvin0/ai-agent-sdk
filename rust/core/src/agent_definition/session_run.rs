use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionPublicationStatus" => Ok(json!(status(input))),
        "sessionRunOutcome" => terminal_outcome(input, host),
        _ => Err(Fault::new("TypeError", "Unknown session run policy")),
    }
}

fn flag(input: &Value, key: &str) -> bool {
    input.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn status(input: &Value) -> &'static str {
    let reason = input.get("reason").and_then(Value::as_str);
    if flag(input, "aborted") || reason == Some("aborted") {
        return "aborted";
    }
    if flag(input, "failed") || reason == Some("error") {
        return "error";
    }
    "success"
}

fn terminal_outcome(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if flag(input, "missing") {
        let id = input.get("agentId").and_then(Value::as_str).unwrap_or_default();
        return Err(Fault::new(
            "Error",
            format!("agent session '{id}' ended without agent-end"),
        ));
    }
    if flag(input, "aborted") {
        return host("throwAbort", Value::Null);
    }
    if !flag(input, "recovered") && flag(input, "usageRequired") {
        return host("throwUsageRequired", Value::Null);
    }
    Ok(Value::Null)
}

#[derive(Clone, Copy)]
pub(crate) enum Modality {
    Image,
    Document,
}

impl Modality {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
        }
    }
}

pub(crate) struct Runtime {
    pub(crate) memory: bool,
    pub(crate) prepare_tools: bool,
}

pub(crate) struct Finish {
    pub(crate) threw: bool,
    pub(crate) failed: bool,
    pub(crate) one_shot: bool,
}

pub(crate) struct Facts {
    pub(crate) aborted: bool,
    pub(crate) errored: bool,
    pub(crate) one_shot: bool,
}

pub(crate) enum Action<E> {
    LoadMemory,
    PrepareTools,
    ReportTools,
    BeginLifecycle,
    PrepareSkills,
    AppendInput { lifecycle: bool },
    RequireModality(Modality),
    PumpEvents,
    VerifyEnd,
    CommitMemory,
    FinishLifecycle(Finish),
    Drain,
    DrainFailure(E),
    Report,
    RejectTask(E),
    PreparePublication,
    Publish,
    RejectPublication(E),
    Release,
}

pub(crate) enum Check<E> {
    HasLifecycle,
    Modality(Modality),
    MemoryWritable,
    WorkFailure(E),
    TerminalOpen,
    ClaimTerminal,
}

pub(crate) trait Port {
    type Error;

    async fn action(&self, action: Action<Self::Error>) -> Result<(), Self::Error>;
    async fn check(&self, check: Check<Self::Error>) -> Result<bool, Self::Error>;
    async fn runtime(&self) -> Result<Runtime, Self::Error>;
    async fn facts(&self) -> Result<Facts, Self::Error>;
}

pub(crate) async fn execute<P: Port>(port: &P) -> Result<(), P::Error> {
    let failed = match work(port).await {
        Ok(()) => false,
        Err(error) => port.check(Check::WorkFailure(error)).await?,
    };
    let facts = port.facts().await?;
    port.action(Action::FinishLifecycle(Finish {
        threw: failed,
        failed: !facts.aborted && (failed || facts.errored),
        one_shot: facts.one_shot,
    }))
    .await?;
    finish(port).await
}

async fn work<P: Port>(port: &P) -> Result<(), P::Error> {
    let runtime = port.runtime().await?;
    prepare(port, &runtime).await?;
    admit(port).await?;
    port.action(Action::PumpEvents).await?;
    port.action(Action::VerifyEnd).await?;
    if runtime.memory && port.check(Check::MemoryWritable).await? {
        port.action(Action::CommitMemory).await?;
    }
    Ok(())
}

async fn prepare<P: Port>(port: &P, runtime: &Runtime) -> Result<(), P::Error> {
    if runtime.memory {
        port.action(Action::LoadMemory).await?;
    }
    if runtime.prepare_tools {
        port.action(Action::PrepareTools).await?;
    }
    port.action(Action::ReportTools).await?;
    Ok(())
}

async fn admit<P: Port>(port: &P) -> Result<(), P::Error> {
    if port.check(Check::HasLifecycle).await? {
        port.action(Action::BeginLifecycle).await?;
    }
    port.action(Action::PrepareSkills).await?;
    let lifecycle = port.check(Check::HasLifecycle).await?;
    port.action(Action::AppendInput { lifecycle }).await?;
    for modality in [Modality::Image, Modality::Document] {
        if port.check(Check::Modality(modality)).await? {
            port.action(Action::RequireModality(modality)).await?;
        }
    }
    Ok(())
}

async fn finish<P: Port>(port: &P) -> Result<(), P::Error> {
    if let Err(error) = port.action(Action::Drain).await {
        port.action(Action::DrainFailure(error)).await?;
    }
    if let Err(error) = port.action(Action::Report).await {
        return port.action(Action::RejectTask(error)).await;
    }
    if !port.check(Check::TerminalOpen).await? {
        return Ok(());
    }
    port.action(Action::PreparePublication).await?;
    if !port.check(Check::ClaimTerminal).await? {
        return Ok(());
    }
    let publication = match port.action(Action::Publish).await {
        Ok(()) => Ok(()),
        Err(error) => port.action(Action::RejectPublication(error)).await,
    };
    port.action(Action::Release).await?;
    publication
}

struct WirePort<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

pub async fn run(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    execute(&WirePort { host, signal }).await?;
    Ok(Value::Null)
}

impl<H: Host> WirePort<'_, H> {
    async fn call(&self, effect: &str, value: Value) -> Result<Value, Value> {
        call(self.host, self.signal, effect, value).await
    }
}

impl<H: Host> Port for WirePort<'_, H> {
    type Error = Value;

    async fn action(&self, action: Action<Value>) -> Result<(), Value> {
        let (name, payload) = match action {
            Action::LoadMemory => ("loadMemory", Value::Null),
            Action::PrepareTools => ("prepareTools", Value::Null),
            Action::ReportTools => ("reportTools", Value::Null),
            Action::BeginLifecycle => ("beginLifecycle", Value::Null),
            Action::PrepareSkills => ("prepareSkills", Value::Null),
            Action::AppendInput { lifecycle: true } => ("appendLifecycleInput", Value::Null),
            Action::AppendInput { lifecycle: false } => ("appendInput", Value::Null),
            Action::RequireModality(modality) => ("requireModality", json!(modality.name())),
            Action::PumpEvents => ("pumpEvents", Value::Null),
            Action::VerifyEnd => ("verifyEnd", Value::Null),
            Action::CommitMemory => ("commitMemory", Value::Null),
            Action::FinishLifecycle(finish) => (
                "finishLifecycle",
                json!({"threw": finish.threw, "failed": finish.failed, "oneShot": finish.one_shot}),
            ),
            Action::Drain => ("drain", Value::Null),
            Action::DrainFailure(error) => ("drainFailure", error),
            Action::Report => ("report", Value::Null),
            Action::RejectTask(error) => ("rejectTask", error),
            Action::PreparePublication => ("preparePublication", Value::Null),
            Action::Publish => ("publish", Value::Null),
            Action::RejectPublication(error) => ("rejectPublication", error),
            Action::Release => ("release", Value::Null),
        };
        self.call(name, payload).await?;
        Ok(())
    }

    async fn check(&self, check: Check<Value>) -> Result<bool, Value> {
        let (name, payload) = match check {
            Check::HasLifecycle => ("hasLifecycle", Value::Null),
            Check::Modality(modality) => ("checkModality", json!(modality.name())),
            Check::MemoryWritable => ("memoryWritable", Value::Null),
            Check::WorkFailure(error) => ("workFailure", error),
            Check::TerminalOpen => ("terminalOpen", Value::Null),
            Check::ClaimTerminal => ("claimTerminal", Value::Null),
        };
        Ok(self.call(name, payload).await? == Value::Bool(true))
    }

    async fn runtime(&self) -> Result<Runtime, Value> {
        let facts = self.call("loadRuntime", Value::Null).await?;
        Ok(Runtime {
            memory: flag(&facts, "memory"),
            prepare_tools: flag(&facts, "prepareTools"),
        })
    }

    async fn facts(&self) -> Result<Facts, Value> {
        let facts = self.call("facts", Value::Null).await?;
        Ok(Facts {
            aborted: flag(&facts, "aborted"),
            errored: facts.get("reason").and_then(Value::as_str) == Some("error"),
            one_shot: flag(&facts, "oneShot"),
        })
    }
}

use super::super::super::*;

external! { host ExperimentalNestedCallOptions => TypeExperimentalNestedCallOptions }
external! { data ExperimentalNestedLoadResult => TypeExperimentalNestedLoadResult }
external! { data ExperimentalNestedToolDescriptor => TypeExperimentalNestedToolDescriptor }
external! { data ExperimentalNestedToolResult => TypeExperimentalNestedToolResult }

record! {
    #[doc = "Limits every executor must enforce. Executor packages may add their own"]
    #[doc = "(worker heap, reply size); these are the ones a host reasons about."]
    exported named data CodeModeLimits {
        #[doc = "Wall-clock allowance for one run, excluding time children spend waiting for a person."]
        readonly wall_ms: f64 => "wallMs";
        #[doc = "Guest CPU allowance. Time spent waiting for the host does not count."]
        readonly cpu_ms: f64 => "cpuMs";
        #[doc = "Guest heap limit. Not a total process memory limit."]
        readonly memory_bytes: f64 => "memoryBytes";
        #[doc = "Largest accepted source, in UTF-8 bytes."]
        readonly max_source_bytes: f64 => "maxSourceBytes";
        #[doc = "Maximum retained console payload in UTF-8 bytes."]
        readonly max_log_bytes: f64 => "maxLogBytes";
        #[doc = "Largest result the run may return, in UTF-8 bytes of its JSON form."]
        readonly max_result_bytes: f64 => "maxResultBytes";
    }
}

publish! {
    emit_0
    imports []
    items [
        CodeModeLimits,
    ]
}

record! {
    #[doc = "The only way out of the sandbox. Every call goes through the scheduler's"]
    #[doc = "admission, policy, approval, checkpoint and interceptor stages."]
    exported named host CodeModeBridge {
        method call:
            JsFn<
                (
                    Arg<symbols::ToolName, String>,
                    Arg<symbols::Args, JsonValue>,
                    OptArg<symbols::Options, ExperimentalNestedCallOptions>,
                ),
                Promise<ExperimentalNestedToolResult>,
            > => "call";
        method load: JsFn<(Arg<symbols::Handle, String>,), ExperimentalNestedLoadResult> => "load";
    }
}

record! {
    exported named host CodeModeRequest {
        #[doc = "Source exactly as the model wrote it."]
        readonly code: String => "code";
        #[doc = "The granted tools, captured when the run started."]
        readonly catalog: ReadonlyArray<ExperimentalNestedToolDescriptor> => "catalog";
        readonly limits: CodeModeLimits => "limits";
        #[doc = "Host-supplied code run before the model's code, with no extra authority."]
        readonly prelude: String => "prelude", "Option::is_none";
        readonly waits:
            JsFn<
                (Arg<symbols::Listener, JsFn<(Arg<symbols::Waiting, bool>,), Void>>,),
                JsFn<(), Void>,
            > => "waits", "Option::is_none";
        #[doc = "Aborted when the turn is cancelled. The executor must stop the guest."]
        readonly signal: AbortSignal => "signal";
    }
}

record! {
    exported named data CodeModeError {
        #[doc = "Stable machine-readable code, e.g. `PROGRAM_DEADLINE`."]
        readonly code: String => "code";
        #[doc = "Shown to the model. Never a stack trace."]
        readonly message: String => "message";
    }
}

record! {
    internal inline data CodeModeRunResultLogsDropped {
        readonly entries: f64 => "entries";
        readonly bytes: f64 => "bytes";
    }
}

record! {
    exported named data CodeModeRunResult {
        readonly result: JsonValue => "result", "Option::is_none";
        readonly error: CodeModeError => "error", "Option::is_none";
        #[doc = "Console output captured from the guest, in order."]
        readonly logs_dropped: CodeModeRunResultLogsDropped => "logsDropped", "Option::is_none";
        readonly logs: ReadonlyArray<String> => "logs";
    }
}

literals! {
    internal inline CodeModeExecutorCallStyle {
        Await => "await",
        Direct => "direct",
    }
}

record! {
    #[doc = "Runs model-written code in isolation. Implementations must fail closed:"]
    #[doc = "when the sandbox is unavailable they return an error, never evaluate on"]
    #[doc = "the host."]
    exported named host CodeModeExecutor {
        #[doc = "How guest code calls tools. Defaults to `await`."]
        readonly call_style: CodeModeExecutorCallStyle => "callStyle", "Option::is_none";
        #[doc = "Short identifier for traces and diagnostics, e.g. `quickjs-async`."]
        readonly id: String => "id";
        method execute:
            JsFn<
                (Arg<symbols::Request, CodeModeRequest>, Arg<symbols::Bridge, CodeModeBridge>),
                Promise<CodeModeRunResult>,
            > => "execute";
        #[doc = "Releases pooled resources. Optional."]
        method close: JsFn<(), Promise<Void>> => "close", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        CodeModeBridge,
        CodeModeRequest,
        CodeModeError,
        CodeModeRunResult,
        CodeModeExecutor,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        Bridge => "bridge",
        Handle => "handle",
        Listener => "listener",
        Options => "options",
        Request => "request",
        ToolName => "toolName",
        TypeExperimentalNestedCallOptions => "ExperimentalNestedCallOptions",
        TypeExperimentalNestedLoadResult => "ExperimentalNestedLoadResult",
        TypeExperimentalNestedToolDescriptor => "ExperimentalNestedToolDescriptor",
        TypeExperimentalNestedToolResult => "ExperimentalNestedToolResult",
        Waiting => "waiting",
    }
}

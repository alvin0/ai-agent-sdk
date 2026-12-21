use super::super::super::*;

external! { host Uint32Array => TypeUint32Array }

record! {
    internal named host McpTask {
        method poll: JsFn<(), String> => "poll";
        method complete_json: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>), Void> => "completeJson";
        method fail: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>), Void> => "fail";
        method abort: JsFn<(Arg<symbols::Json, String>,), Void> => "abort";
        method free: JsFn<(), Void> => "free";
    }
}

record! {
    exported named host McpPolicy {
        method set_generation: JsFn<(Arg<symbols::Active, bool>,), f64> => "setGeneration";
        method accepts_generation: JsFn<(Arg<symbols::Token, f64>,), bool> => "acceptsGeneration";
        method close: JsFn<(), Void> => "close";
        method free: JsFn<(), Void> => "free", "Option::is_none";
        method mark_connected: JsFn<(Arg<symbols::At, f64>,), Void> => "markConnected";
        readonly reconnect_attempts: f64 => "reconnectAttempts";
        method reconnect_needs_time: JsFn<(Arg<symbols::TimerPending, bool>,), bool> => "reconnectNeedsTime";
        method plan_reconnect: JsFn<(Arg<symbols::TimerPending, bool>, Arg<symbols::Now, f64>), f64> => "planReconnect";
    }
}

record! {
    exported named host McpRuntime {
        method mcp_js_bridge:
            JsFn<
                (
                    Arg<symbols::Method, String>,
                    Arg<symbols::Input, Vec<Unknown>>,
                    Arg<symbols::Hooks, Obj>,
                ),
                Unknown,
            > => "mcpJsBridge";
        method mcp_task: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>), McpTask> => "mcpTask";
        method mcp_dispatch:
            JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>), String> => "mcpDispatch";
        method mcp_catalog_plan: JsFn<(Arg<symbols::Words, Uint32Array>,), Uint32Array> => "mcpCatalogPlan";
        readonly mcp_policy:
            JsConstructor<
                (
                    Arg<symbols::Enabled, bool>,
                    Arg<symbols::InitialDelayMs, f64>,
                    Arg<symbols::MaxDelayMs, f64>,
                    Arg<symbols::MaxAttempts, f64>,
                ),
                McpPolicy,
            > => "McpPolicy";
    }
}

literals! {
    internal named McpBackend {
        Native => "native",
        Wasm => "wasm",
    }
}

publish! {
    emit_0
    imports []
    items [
        McpTask,
        McpPolicy,
        McpRuntime,
        McpBackend,
    ]
}

pub mod symbols {
    symbols! {
        Active => "active",
        At => "at",
        Enabled => "enabled",
        Hooks => "hooks",
        Id => "id",
        InitialDelayMs => "initialDelayMs",
        Input => "input",
        Json => "json",
        MaxAttempts => "maxAttempts",
        MaxDelayMs => "maxDelayMs",
        Method => "method",
        Now => "now",
        Operation => "operation",
        TimerPending => "timerPending",
        Token => "token",
        TypeUint32Array => "Uint32Array",
        Words => "words",
    }
}

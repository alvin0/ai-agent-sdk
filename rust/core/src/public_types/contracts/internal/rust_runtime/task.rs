//! Core contract schema for `internal/rust-runtime/task.ts`.

use crate::public_types::*;
schema_ref!(host ArrayBuffer => "ArrayBuffer");
projected_ref!(ByteArray => "Uint8Array" = Vec<u8>);

union! {
    internal inline host RustTaskRequestBodyResultUnion {
        Uint8Array(Box<Uint8Array<ArrayBuffer>>),
        Null(Null),
    }
}

union! {
    internal inline host RustTaskCompleteBytesBytesUnion {
        Uint8Array(Box<ByteArray>),
        Null(Null),
    }
}

record! {
    exported named host RustTask {
        method run_owned: JsFn<(Arg<symbols::Args, Tuple<(RustTask, Obj, Obj,
            JsFn<(Arg<symbols::Error, Unknown>,), bool>,), false>>,), Promise<Unknown>>
            => "runOwned", "Option::is_none";
        method poll: JsFn<(), String> => "poll";
        method request_body: JsFn<(Arg<symbols::Id, f64>,), RustTaskRequestBodyResultUnion> => "requestBody";
        method complete_json: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>,), Void> => "completeJson";
        method complete_bytes: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Bytes,
            RustTaskCompleteBytesBytesUnion>,), Void> => "completeBytes";
        method fail: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Json, String>,), Void> => "fail";
        method abort: JsFn<(Arg<symbols::Json, String>,), Void> => "abort";
        method free: JsFn<(), Void> => "free";
    }
}

union! {
    internal inline host RustSyncDispatchResultUnion {
        String(String),
        Uint8Array(Box<ByteArray>),
    }
}

alias! {
    exported RustSyncDispatch = JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Payload, String>,),
        RustSyncDispatchResultUnion>;
}

record! {
    exported named host PreparedProviderBody {
        method task: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync, RustSyncDispatch>,), RustTask> => "task";
    }
}

record! {
    internal named host ProgramWaitState {
        method start: JsFn<(), f64> => "start";
        method release: JsFn<(Arg<symbols::Id, f64>,), bool> => "release";
        method subscribe: JsFn<(Arg<symbols::Id, f64>,), f64> => "subscribe";
        method unsubscribe: JsFn<(Arg<symbols::Id, f64>,), Void> => "unsubscribe";
        method next_subscriber: JsFn<(Arg<symbols::Id, f64>,), f64> => "nextSubscriber";
        method timer: JsFn<(Arg<symbols::Remaining, f64>, Arg<symbols::Now, f64>,), f64> => "timer";
        method timer_event: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Waiting, bool>, Arg<symbols::Now, f64>,
            ), f64> => "timerEvent";
        method drop_timer: JsFn<(Arg<symbols::Id, f64>,), Void> => "dropTimer";
    }
}

record! {
    internal named host RuntimeJournalState {
        method policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,), String> => "policy";
        method task: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,), RustTask> => "task";
    }
}

record! {
    internal inline host RustTaskBindingsRustTaskShape {
        readonly prototype: RustTask => "prototype";
    }
}

union! {
    internal inline host RustTaskBindingsSseCollectBodyUnion {
        Uint8Array(Box<ByteArray>),
        Null(Null),
    }
}

record! {
    internal inline host RustTaskBindingsPreparedProviderBodyShape {
        method create: JsFn<(), PreparedProviderBody> => "create";
    }
}

record! {
    exported named host RustTaskBindings {
        method run_js_rust_task: JsFn<(Arg<symbols::Args, Tuple<(RustTask, Obj, Obj,
            JsFn<(Arg<symbols::Error, Unknown>,), bool>,), false>>,), Promise<Unknown>> => "runJsRustTask";
        method sdk_js_glue: JsFn<(Arg<symbols::Method, String>, Arg<symbols::Args, Vec<Unknown>>,
            Arg<symbols::Hooks, Obj>,), Unknown> => "sdkJsGlue";
        method provider_http_js_bridge: JsFn<(Arg<symbols::Method, String>, Arg<symbols::Args, Vec<Unknown>>,
            Arg<symbols::Hooks, Obj>,), Unknown> => "providerHttpJsBridge";
        readonly runtime_journal_state: Constructor<(Arg<symbols::Options, String>,), RuntimeJournalState> =>
            "RuntimeJournalState";
        readonly rust_task: RustTaskBindingsRustTaskShape => "RustTask";
        method sse_collect: JsFn<(Arg<symbols::RequestJson, String>, Arg<symbols::LimitsJson, String>,
            OptArg<symbols::Sync, RustSyncDispatch>, OptArg<symbols::Body,
            RustTaskBindingsSseCollectBodyUnion>,), RustTask> => "sseCollect";
        method team_remote_task: JsFn<(Arg<symbols::MaxBytes, f64>,), RustTask> => "teamRemoteTask";
        method team_wake_task: JsFn<(), RustTask> => "teamWakeTask";
        method team_deadline_task: JsFn<(Arg<symbols::Input, String>,), RustTask> => "teamDeadlineTask";
        method team_managed_join_task: JsFn<(), RustTask> => "teamManagedJoinTask";
        method team_worker_task: JsFn<(Arg<symbols::Operation, String>,), RustTask> => "teamWorkerTask";
        method observation_companion_version: JsFn<(), f64> => "observationCompanionVersion", "Option::is_none";
        method observation_task: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,),
            RustTask> => "observationTask";
        method observation_policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,
            Arg<symbols::Effect, JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Payload, String>,), String>>,
            ), String> => "observationPolicy";
        method model_runtime_policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,
            Arg<symbols::Effect, JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Payload, String>,), String>>,
            ), String> => "modelRuntimePolicy";
        method agent_turn_task: JsFn<(), RustTask> => "agentTurnTask";
        method agent_round_task: JsFn<(Arg<symbols::Input, String>,), RustTask> => "agentRoundTask";
        method model_stream_task: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync, RustSyncDispatch>,
            ), RustTask> => "modelStreamTask", "Option::is_none";
        method model_runtime_decision: JsFn<(Arg<symbols::Operation, f64>, Arg<symbols::Read,
            JsFn<(Arg<symbols::Fact, f64>,), f64>>,), f64> => "modelRuntimeDecision", "Option::is_none";
        method failover_cooldown: JsFn<(Arg<symbols::Code, String>, Arg<symbols::Delay, f64>,), f64> =>
            "failoverCooldown", "Option::is_none";
        method decision_task: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync, RustSyncDispatch>,),
            RustTask> => "decisionTask", "Option::is_none";
        method decision_policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,), String>
            => "decisionPolicy", "Option::is_none";
        method provider_http: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync, RustSyncDispatch>,),
            RustTask> => "providerHttp";
        method agent_definition_task: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync,
            RustSyncDispatch>,), RustTask> => "agentDefinitionTask";
        readonly prepared_provider_body: RustTaskBindingsPreparedProviderBodyShape => "PreparedProviderBody";
        method provider_endpoint_policy_version: JsFn<(), f64> => "providerEndpointPolicyVersion", "Option::is_none";
        method provider_http_policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,
            Arg<symbols::Effect, JsFn<(Arg<symbols::Kind, String>, Arg<symbols::Payload, String>,), String>>,
            ), String> => "providerHttpPolicy";
        method embedding_call: JsFn<(Arg<symbols::Input, String>, OptArg<symbols::Sync, RustSyncDispatch>,),
            RustTask> => "embeddingCall";
        method code_mode_call: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Args, String>,), String>
            => "codeModeCall";
        method code_mode_run: JsFn<(Arg<symbols::Input, String>,), RustTask> => "codeModeRun";
        method tool_policy: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,), String> =>
            "toolPolicy";
        method tool_callback: JsFn<(Arg<symbols::Callback, String>,), RustTask> => "toolCallback";
        method tool_parallel: JsFn<(Arg<symbols::Input, String>,), RustTask> => "toolParallel";
        readonly program_wait_state: Constructor<(), ProgramWaitState> => "ProgramWaitState";
        method tool_timer: JsFn<(Arg<symbols::Milliseconds, f64>,), RustTask> => "toolTimer";
        method agent_task: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,
            OptArg<symbols::Sync, RustSyncDispatch>,), RustTask> => "agentTask";
        method call_host: JsFn<(Arg<symbols::Callback, String>, Arg<symbols::PayloadJson, String>,),
            RustTask> => "callHost";
    }
}

publish_schema! {
    emit {
        item(RustTask);
        item(RustSyncDispatch);
        item(PreparedProviderBody);
        item(ProgramWaitState);
        item(RuntimeJournalState);
        item(RustTaskBindings);
    }
}

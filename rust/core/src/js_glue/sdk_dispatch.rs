#[cfg(feature = "decision")]
use super::decision;
#[cfg(feature = "companion-mcp")]
use super::mcp_server;
use super::{
    Js, JsResult, auth_cli, auth_credential, auth_file, auth_loopback, auth_oauth_environment, auth_provider,
    auth_store, bus, code_mode_tool, hook_command, hook_http, hook_settings, http2_default, http2_fetch, http2_pool,
    http2_request, http2_response, indexeddb, indexeddb_support, instructions_node, journal, mcp_node_server,
    mcp_stdio_client, otel_lifecycle, quickjs, runtime_journal, skill_filesystem, skill_filesystem_provider,
    testkit_embedding, testkit_embedding_suite, testkit_generation, testkit_report,
};

pub fn sdk_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        #[cfg(feature = "companion-mcp")]
        "mcpPreferredServer" => mcp_server::preferred(js, js.get(&args, "0")?, hooks),
        "mcpStdioCreate" => mcp_stdio_client::create(js, js.get(&args, "0")?, hooks),
        "mcpStdioConnect" => mcp_stdio_client::connect(js, js.get(&args, "0")?, hooks),
        "mcpStdioTransport" | "mcpNodeServer" => mcp_node_server::dispatch(js, method, args, hooks),
        "authProviderOptions" | "authCodexLegacyPlugin" | "authCodexImage" | "authProviderCreate" => {
            auth_provider::dispatch(js, method, &args, &hooks)
        }
        "authOAuthEnvironment" => auth_oauth_environment::apply(js, js.get(&args, "0")?, &js.get(&args, "1")?),
        "authFile" => auth_file::dispatch(js, &args, hooks),
        "authPath" | "authRevision" | "authEncode" | "authFileStore" => auth_store::dispatch(js, method, &args, &hooks),
        "authCliMessage" | "authCliProgress" | "authCliSignals" | "authCli" | "authNode" => {
            auth_cli::dispatch(js, method, &args, hooks)
        }
        "authCredentialFactory" => auth_credential::factory(js, hooks),
        "authLoopback" => auth_loopback::open(js, js.get(&args, "0")?, hooks),
        #[cfg(feature = "decision")]
        "decisionBridge" => decision::task_host::bridge(js, hooks),
        #[cfg(feature = "decision")]
        "decisionFactory" => decision::factory(js, hooks, js.get(&args, "0")?),
        "embeddingConformance" => testkit_embedding_suite::dispatch(js, args, hooks),
        "generationConformance" => testkit_generation::dispatch(js, args, hooks),
        "testkitReport" => testkit_report::dispatch(js, args, hooks),
        "skillFilesystemProvider" | "skillFilesystemDiscover" | "skillFilesystemPlugin" => {
            skill_filesystem_provider::dispatch(js, method, &args, hooks)
        }
        "skillFilesystem" => skill_filesystem::run(js, args, hooks),
        "runtimeJournal" => runtime_journal::open_with(js, &args, hooks),
        "hookCommand" => hook_command::create(js, js.get(&args, "0")?, hooks),
        "hookHttp" => hook_http::create(js, js.get(&args, "0")?, js.get(&args, "1")?, hooks),
        "hookSettings" => hook_settings::load(js, js.get(&args, "0")?, hooks),
        "http2Fetch" => http2_fetch::open(js, js.get(&args, "0")?, hooks),
        "http2Default" | "http2DefaultOptions" | "http2Builtin" | "http2FetchReplaced" | "http2Dispatcher" => {
            http2_default::dispatch(js, method, &args, &hooks)
        }
        "http2Request" => http2_request::dispatch(js, &args, &hooks),
        "http2Response" => http2_response::dispatch(js, &args, hooks),
        "http2Pool" => http2_pool::open(js, js.get(&args, "0")?, hooks),
        "otelLifecycle" => otel_lifecycle::dispatch(js, js.get(&args, "0")?, js.get(&args, "1")?, hooks),
        "instructionsConfig"
        | "instructionsDedupe"
        | "instructionsRender"
        | "instructionsSection"
        | "instructionsTask"
        | "instructionsPolicy" => instructions_node::dispatch(js, method, &args, hooks),
        "indexedDbExporter" => indexeddb::open(js, args, hooks),
        "indexedDbSupport" => indexeddb_support::dispatch(js, args, hooks),
        "embeddingCase" | "copilotExchange" | "embeddingConformanceInputs" => testkit_case(js, method, args, hooks),
        "quickJsExecutor" => quickjs::create(js, js.get(&args, "0")?, hooks),
        "codeModeLimits" | "codeModeTool" | "codeModeCountedBridge" | "codeModeProvider" | "codeModeMcp" => {
            code_mode_tool::dispatch(js, method, &args, &hooks)
        }
        "observationBus" => bus::open(js, js.get(&args, "0")?, hooks),
        "advancedJournal" => journal::journal_bridge(js, method, args, hooks),
        "nodeObservation" => super::node_observation::dispatch(js, args, hooks),
        "fetchObservation" => super::observation_fetch::dispatch(js, args, hooks),
        "observationLifecycle" => super::observation_lifecycle::dispatch(js, args, hooks),
        _ => Err(js.error("TypeError", "Unknown SDK JavaScript operation")),
    }
}

/// Testkit cases: embedding conformance or the scripted Copilot token exchange.
fn testkit_case<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "copilotExchange" => super::testkit_copilot::exchange(js, &args, hooks),
        "embeddingConformanceInputs" => super::c1c_policy::conformance_inputs(js, &args),
        _ => testkit_embedding::dispatch(js, args, hooks),
    }
}

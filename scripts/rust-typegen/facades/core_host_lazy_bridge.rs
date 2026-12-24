use super::super::quote;
use super::{Binding, Module, Packet, constant_hooks, link};

pub(super) fn decision(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("ModelError"), Binding::Value("normalizeModelFailure")],
        "../../errors/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("getRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Value("createRustHost")], "./host.ts");
    link(module, false, &[Binding::Value("runRustTask")], "./executor.ts");

    LazyBridge {
        name: "installDecisionBridge",
        symbol: "@alvin0/ai-agent-sdk/decision-bridge",
        source: BridgeSource::Dispatch {
            runtime: "getRustRuntime",
            required: &["decisionPolicy", "decisionTask", "sdkJsGlue"],
            dispatch: "sdkJsGlue",
            operation: "decisionBridge",
            hooks: &[
                "decisionPolicy",
                "decisionTask",
                "sdkJsGlue",
                "createRustHost",
                "runRustTask",
                "ModelError",
                "normalizeModelFailure",
            ],
        },
    }
    .emit(module);
}

pub(super) fn provider_http(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("runCoreCapabilityAsync")],
        "../../platform/capability-operation.ts",
    );
    link(module, false, &[Binding::Value("plainData")], "./plain.ts");
    link(
        module,
        false,
        &[Binding::Value("captureCatalogModel")],
        "./catalog-window.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("AgentSdkError"), Binding::Value("ModelError")],
        "../../errors/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("getProviderSelection")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createRustHost"), Binding::Value("runRustTask")],
        "./index.ts",
    );
    link(module, false, &[Binding::Value("RedirectError")], "./host.ts");
    link(
        module,
        false,
        &[Binding::Value("providerHttpAdapter")],
        "./http-adapter.ts",
    );

    constant_hooks(
        module,
        "hooks",
        &[
            ("AgentSdkError", Packet::Argument("AgentSdkError")),
            ("ModelError", Packet::Argument("ModelError")),
            ("RedirectError", Packet::Argument("RedirectError")),
            ("createRustHost", Packet::Argument("createRustHost")),
            ("runRustTask", Packet::Argument("runRustTask")),
            ("adapter", Packet::Argument("providerHttpAdapter")),
            ("runCoreCapabilityAsync", Packet::Argument("runCoreCapabilityAsync")),
            ("plainData", Packet::Argument("plainData")),
            ("catalog", Packet::Argument("captureCatalogModel")),
        ],
        true,
    );
    LazyBridge {
        name: "installProviderHttpBridge",
        symbol: "@alvin0/ai-agent-sdk/provider-http-bridge",
        source: BridgeSource::Factory {
            runtime: "getProviderSelection",
            required: "providerHttp",
            dispatch: "coreJsGlue",
            operation: "providerBridgeFactory",
            hooks: "hooks",
        },
    }
    .emit(module);
}

enum BridgeSource {
    Dispatch {
        runtime: &'static str,
        required: &'static [&'static str],
        dispatch: &'static str,
        operation: &'static str,
        hooks: &'static [&'static str],
    },
    Factory {
        runtime: &'static str,
        required: &'static str,
        dispatch: &'static str,
        operation: &'static str,
        hooks: &'static str,
    },
}

struct LazyBridge {
    name: &'static str,
    symbol: &'static str,
    source: BridgeSource,
}

impl LazyBridge {
    fn emit(self, module: &mut Module) {
        let Self { name, symbol, source } = self;
        let symbol = quote(symbol);
        module.line(&format!("export function {name}(adapter: object): void {{"));
        module.line(&format!("  Object.defineProperty(adapter, Symbol.for({symbol}), {{"));
        module.line("    get() {");
        match source {
            BridgeSource::Dispatch {
                runtime,
                required,
                dispatch,
                operation,
                hooks,
            } => {
                let bindings = required.join(", ");
                let missing = required
                    .iter()
                    .map(|binding| format!("!{binding}"))
                    .collect::<Vec<_>>()
                    .join(" || ");
                let operation = quote(operation);
                let hooks = hooks.join(", ");
                module.line(&format!("      const {{ {bindings} }} = {runtime}() ?? {{}}"));
                module.line(&format!("      if ({missing}) return undefined"));
                module.line(&format!("      return {dispatch}({operation}, [], {{ {hooks} }})"));
            }
            BridgeSource::Factory {
                runtime,
                required,
                dispatch,
                operation,
                hooks,
                ..
            } => {
                let operation = quote(operation);
                module.line(&format!("      const selection = {runtime}()"));
                module.line(&format!(
                    "      if (typeof selection?.binding.{required} !== 'function') return undefined"
                ));
                module.line(&format!(
                    "      return selection.providerBridge ?? selection.binding.{dispatch}({operation}, [selection, {hooks}()])"
                ));
            }
        }
        module.line("    },");
        module.line("  })");
        module.line("}");
    }
}

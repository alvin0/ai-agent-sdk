use super::super::quote;
use super::{Binding, Module, link};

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
    module.line("export { installProviderHttpBridge } from './provider-binding.ts'");
}

enum BridgeSource {
    Dispatch {
        runtime: &'static str,
        required: &'static [&'static str],
        dispatch: &'static str,
        operation: &'static str,
        hooks: &'static [&'static str],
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
        }
        module.line("    },");
        module.line("  })");
        module.line("}");
    }
}

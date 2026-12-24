use super::super::{Generic, applied, quote};
use super::{Binding, Module, Parameter, Signature, Type, link, named, project};

pub(super) fn http_adapter(module: &mut Module) {
    project(module, crate::contracts::internal::rust_host::http_adapter::emit);
    link(
        module,
        false,
        &[Binding::Value("ModelError"), Binding::Value("AgentSdkError")],
        "../../errors/index.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("forwardHttpStream"),
            Binding::Value("captureHttpOperation"),
            Binding::Value("captureHttpHeaders"),
            Binding::Value("awaitProviderEffect"),
        ],
        "./http-effects.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("waitForTimer"), Binding::Value("RedirectError")],
        "./host.ts",
    );
    let signature = Signature::new(
        vec![
            Parameter::required(
                "bridge",
                Type::Indexed(
                    Box::new(named("RustTaskBindings")),
                    Box::new(crate::render::literal("providerHttpJsBridge")),
                ),
            ),
            Parameter::required(
                "prepared",
                Type::Callback(vec![], Box::new(named("PreparedProviderBody"))),
            ),
            Parameter::required(
                "iterate",
                Type::Callback(
                    vec![super::argument("bridge", named("AdapterStream"), false, false)],
                    Box::new(applied("AsyncIterable", vec![named("unknown")])),
                ),
            ),
        ],
        Type::Callback(
            ["receiver", "prototype", "host"]
                .into_iter()
                .map(|name| super::argument(name, named("object"), false, false))
                .collect(),
            Box::new(named("AdapterMethods")),
        ),
    );
    // One class for every receiver. Only the opaque owner packet varies.
    module.line("class HttpMethods implements AdapterMethods {");
    module.line("  private readonly handle: { invoke: RustTaskBindings['providerHttpJsBridge']; owner: unknown[] }");
    module.line("  constructor(handle: HttpMethods['handle']) { this.handle = handle }");
    for (name, op) in [
        ("list", "httpAdapterList"),
        ("resolve", "httpAdapterResolve"),
        ("prepare", "httpAdapterPrepare"),
        ("stream", "httpAdapterStream"),
    ] {
        let ty = format!("AdapterMethods[{}]", quote(name));
        module.line(&format!("  {name}(...args: Parameters<{ty}>): ReturnType<{ty}> {{"));
        module.line(&format!(
            "    return this.handle.invoke({}, this.handle.owner, args) as ReturnType<{ty}>",
            quote(op)
        ));
        module.line("  }");
    }
    module.line("}");
    let declaration = signature.render(module);
    module.line(&format!("export function providerHttpAdapter{declaration} {{"));
    module.line("  const api = { ModelError, AgentSdkError, prepared, iterate, forwardHttpStream, captureHttpOperation, captureHttpHeaders, awaitProviderEffect, waitForTimer, RedirectError }");
    module.line("  return (receiver, prototype, host) => new HttpMethods({ invoke: bridge, owner: [receiver, prototype, host, api] })");
    module.line("}");
}

pub(super) fn definition_task(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("runRustTask"), Binding::Type("RunRustTaskOptions")],
        "./executor.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createRustHost"), Binding::Type("RustCallback")],
        "./host.ts",
    );
    CallbackTask {
        name: "agentDefinitionTask",
        runtime: "requireAgentRuntime",
        binding: "agentDefinitionTask",
        missing: "The @alvin0/ai-agent-sdk-core package requires the Rust runtime",
    }
    .emit(module);
}

struct CallbackTask {
    name: &'static str,
    runtime: &'static str,
    binding: &'static str,
    missing: &'static str,
}

impl CallbackTask {
    fn emit(self, module: &mut Module) {
        let Self {
            name,
            runtime,
            binding,
            missing,
        } = self;
        let signature = Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("object")),
                Parameter::required(
                    "callbacks",
                    applied("Record", vec![named("string"), named("RustCallback")]),
                ),
                Parameter::optional("options", named("RunRustTaskOptions")),
            ],
            result: applied("Promise", vec![named("T")]),
        };
        let declaration = signature.render(module);
        let missing = quote(missing);
        module.line(&format!("export function {name}{declaration} {{"));
        module.line(&format!("  const runtime = {runtime}()"));
        module.line(&format!(
            "  if (typeof runtime.{binding} !== 'function') throw new Error({missing})"
        ));
        module.line("  const host = createRustHost({ callbacks: new Map(Object.entries(callbacks)) })");
        module.line(&format!(
            "  const task = runtime.{binding}(JSON.stringify({{ ...input, operation }}), host.sync)"
        ));
        module.line("  return runRustTask(task, host, options) as Promise<T>");
        module.line("}");
    }
}

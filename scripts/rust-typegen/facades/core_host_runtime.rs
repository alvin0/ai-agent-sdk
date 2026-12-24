use super::super::{Binding, link};
use super::{Module, project};

pub(super) fn runtime_index(module: &mut Module) {
    module.line("import { memberError } from './member-error.ts'");
    project(module, crate::contracts::internal::rust_runtime::index::emit);
    RuntimeSelection {
        state: "Selection",
        slot: "current",
        read: "getRustRuntime",
        require: "requireRustRuntime",
        binding: "binding",
        binding_type: "RustRuntime",
        entry: "coreJsGlue",
        install: "installRustRuntime",
        operation: "installCoreRuntime",
        unavailable: "@alvin0/ai-agent-sdk-core requires a Rust runtime",
        views: &[
            ("getPersistentRustRuntime", "persistent", "RustRuntime"),
            ("rustRuntimeBackend", "backend", "RustBackend"),
        ],
        callback: CallbackView {
            name: "encodeNativeContextUtf16",
            field: "encodeNativeContext",
            argument: "bytes",
            argument_type: "ArrayBufferLike",
            result_type: "string",
        },
        options: &[
            ("backend", "RustBackend", false),
            ("binding", "RustRuntime", false),
            ("canFinalizeWasm", "boolean", true),
            ("encodeNativeContext", "NativeContextEncoder", true),
        ],
    }
    .emit(module);
}

struct RuntimeSelection {
    state: &'static str,
    slot: &'static str,
    read: &'static str,
    require: &'static str,
    binding: &'static str,
    binding_type: &'static str,
    entry: &'static str,
    install: &'static str,
    operation: &'static str,
    unavailable: &'static str,
    views: &'static [(&'static str, &'static str, &'static str)],
    callback: CallbackView,
    options: &'static [(&'static str, &'static str, bool)],
}

struct CallbackView {
    name: &'static str,
    field: &'static str,
    argument: &'static str,
    argument_type: &'static str,
    result_type: &'static str,
}

impl RuntimeSelection {
    fn emit(self, module: &mut Module) {
        let Self {
            state,
            slot,
            read,
            require,
            binding,
            binding_type,
            entry,
            install,
            operation,
            unavailable,
            views,
            callback,
            options,
        } = self;
        let fault = super::super::quote(unavailable);
        module.line(&format!("let {slot}: {state} | undefined"));
        module.line(&format!(
            "export function {read}(): {binding_type} | undefined {{ return {slot}?.{binding} }}"
        ));
        module.line(&format!("export function getProviderSelection(): ({state} & {{ readonly providerBridge?: unknown }}) | undefined {{ return {slot} }}"));
        module.line(&format!("export function {require}(): {binding_type} {{"));
        module.line(&format!("  if ({slot} === undefined) throw new Error({fault})"));
        module.line(&format!("  return {slot}.{binding}"));
        module.line("}");
        for (name, field, ty) in views {
            module.line(&format!(
                "export function {name}(): {ty} | undefined {{ return {slot}?.{field} }}"
            ));
        }
        let CallbackView {
            name,
            field,
            argument,
            argument_type,
            result_type,
        } = callback;
        module.line(&format!(
            "export function {name}({argument}: {argument_type}): {result_type} | undefined {{"
        ));
        module.line(&format!("  return {slot}?.{field}?.({argument})"));
        module.line("}");

        let params = options
            .iter()
            .map(|(name, ty, optional)| {
                let mark = if *optional { "?" } else { "" };
                format!("{name}{mark}: {ty}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let args = options.iter().map(|(name, _, _)| *name).collect::<Vec<_>>().join(", ");
        let operation = super::super::quote(operation);
        module.line(&format!("export function {install}({params}): void {{"));
        module.line(&format!("  const runtime = {slot}?.{binding} ?? {binding}"));
        module.line(&format!(
            "  if (typeof runtime.{entry} !== 'function') throw new Error({fault})"
        ));
        module.line(&format!(
            "  {slot} = runtime.{entry}({operation}, [{slot}, {args}, memberError]) as {state}"
        ));
        module.line("}");
    }
}

pub(super) fn host_effects(module: &mut Module) {
    use super::{Type, cached_factory, named};
    use crate::contracts::internal::rust_host::host::{
        Binding as Factory, FetchRequest, LogLevel, RustBody, RustCallback, RustHost, RustHostOptions, RustResponse,
    };

    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime"), Binding::Type("RustSyncDispatch")],
        "../rust-runtime/index.ts",
    );
    module.item::<FetchRequest>();
    module.item::<RustBody>();
    module.item::<RustResponse>();
    module.item::<RustCallback>();
    module.item::<LogLevel>();
    module.item::<RustHost>();
    module.item::<RustHostOptions>();
    module.item::<Factory>();

    cached_factory(
        module,
        "binding",
        "bridge",
        "Binding",
        "requireRustRuntime",
        "hostEffectsFactory",
        &[],
        &["name", "args"],
        true,
    );
    emit_tracked_error(
        module,
        TrackedError {
            class: "RedirectError",
            message: "provider transport rejected a redirect before following it",
            field: "status",
            field_type: Type::Union(vec![named("number"), named("null")]),
            dispatcher: "bridge",
            record: "recordRedirect",
            recognize: "isRedirect",
            read: "redirectStatus",
        },
    );

    super::super::clock_effect::emit(module, super::super::clock_effect::Clock::Host);
    module.line("export function createRustHost(options: RustHostOptions = {}): RustHost {");
    module.line("  const unref = Boolean(options.unrefTimers)");
    module.line("  const data = { options, redirect: RedirectError }");
    module.line("  return {");
    // Keep host callback values on this side of the binding. The factory
    // used to allocate a native closure and bind receiver for every slot.
    for (operation, params, slots) in [
        ("sync", "kind, payload", "options, kind, payload"),
        ("sleep", "ms, signal", "waitForTimer, ms, [signal, unref]"),
        ("fetch", "request, signal", "data, request, signal"),
    ] {
        module.line(&format!(
            "    {operation}: ({params}) => bridge('{operation}', {slots}),"
        ));
    }
    module.line("    call(name, payload, signal) {");
    module.line("      const callback = options.callbacks?.get(name)");
    module.line("      return callback ? callback(payload, signal) : bridge('missingCallback', name)");
    module.line("    },");
    module.line("  }");
    module.line("}");

    emit_cancelable_timer(module, "hostTimer", "bridge", "timer");
}

fn emit_cancelable_timer(module: &mut Module, name: &str, bridge: &str, operation: &str) {
    let operation = super::super::quote(operation);
    module.line(&format!(
        "export function {name}(ms: number, callback: () => void, unref = false): () => void {{"
    ));
    module.line(&format!("  return {bridge}({operation}, ms, callback, unref)"));
    module.line("}");
}

struct TrackedError {
    class: &'static str,
    message: &'static str,
    field: &'static str,
    field_type: super::Type,
    dispatcher: &'static str,
    record: &'static str,
    recognize: &'static str,
    read: &'static str,
}

fn emit_tracked_error(module: &mut Module, error: TrackedError) {
    use super::super::quote;
    let TrackedError {
        class,
        message,
        field,
        field_type,
        dispatcher,
        record,
        recognize,
        read,
    } = error;
    let field_type = field_type.render(&mut module.counts, 0, 0);
    module.line(&format!("export class {class} extends Error {{"));
    module.line(&format!("  constructor({field}: {field_type}) {{"));
    module.line(&format!("    super({})", quote(message)));
    module.line(&format!("    {dispatcher}({}, this, {field})", quote(record)));
    module.line("  }");
    module.line(&format!("  static is(value: unknown): value is {class} {{"));
    module.line(&format!("    return {dispatcher}({}, value)", quote(recognize)));
    module.line("  }");
    module.line(&format!("  get {field}(): {field_type} {{"));
    module.line(&format!("    return {dispatcher}({}, this)", quote(read)));
    module.line("  }");
    module.line("}");
}

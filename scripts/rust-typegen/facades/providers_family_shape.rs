use super::super::{Binding::Value, Module, link, quote};

const SYMBOL: &str = "@alvin0/ai-agent-sdk/provider-http-bridge";

pub(super) fn runtime_dispatch(module: &mut Module, name: &str, accessor: &str) {
    module.line(&format!(
        "function {name}<T>(method: string, args: unknown[], hooks: object): T {{"
    ));
    module.line(&format!("  return {accessor}().glue(method, args, hooks) as T"));
    module.line("}");
}

pub(super) fn family_runtime(module: &mut Module, package: &str, callback: bool) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Value("ModelError")],
        "@alvin0/ai-agent-sdk-core",
    );
    module.line("type Effect = (value: any) => unknown");
    module.line("interface Bridge {");
    if callback {
        module.line("  callback<T>(name: string, invoke: () => T): Promise<T>");
    }
    module.line("  policy<T>(operation: string, input?: unknown, effects?: Record<string, Effect>, error?: Effect): T");
    module.line("  configuration<T>(operation: string, options: object, fallback?: boolean): T");
    module.line("  run<T>(operation: string, input: object, host: {");
    module.line("    callbacks?: ReadonlyMap<string, (payload: any, signal: AbortSignal) => unknown>");
    module.line("    fetch?: typeof fetch");
    module.line("    preserveResponse?: boolean");
    module.line("  }, signal?: AbortSignal, stream?: boolean, error?: Effect): T");
    module.line("}");
    module.line("export function rust(): Bridge {");
    module.line(&format!("  const key = Symbol.for({})", quote(SYMBOL)));
    module.line(
        "  const bridge = (ModelAdapter as unknown as Record<symbol, { family?: Bridge } | undefined>)[key]?.family",
    );
    module.line("  if (bridge === undefined) {");
    missing_runtime(module, package, 4);
    module.line("  }");
    module.line("  return bridge");
    module.line("}");
}

pub(super) fn symbol_dispatch(module: &mut Module, package: &str, prefix: Option<&str>) {
    let receiver = if prefix.is_some() {
        "receiver: object | undefined, "
    } else {
        ""
    };
    let hooks = if prefix.is_some() { "" } else { ", hooks: object" };
    module.line(&format!(
        "function glue<T>(method: string, {receiver}args: unknown[]{hooks}): T {{"
    ));
    module.line(&format!("  const key = Symbol.for({})", quote(SYMBOL)));
    module.line("  type Runtime = { glue(method: string, args: unknown[], hooks: object): unknown }");
    module.line("  const runtime = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]");
    module.line("  if (typeof runtime?.glue !== 'function') {");
    missing_runtime(module, package, 4);
    module.line("  }");
    let (operation, args) = prefix.map_or_else(
        || ("method".to_owned(), "args"),
        |prefix| (format!("{} + method", quote(prefix)), "[receiver, args]"),
    );
    module.line(&format!("  return runtime.glue({operation}, {args}, hooks) as T"));
    module.line("}");
}

fn missing_runtime(module: &mut Module, package: &str, indent: usize) {
    let message = format!("The {package} package requires the core Rust runtime");
    module.line(&format!(
        "{}throw new ModelError({}, 'TRANSPORT')",
        " ".repeat(indent),
        quote(&message)
    ));
}

pub(super) fn embedding_hooks(module: &mut Module, adapter: &str, display: &str) {
    use super::super::quote;
    module.line("const hooks = {");
    module.line(&format!("  displayName: {},", quote(display)));
    module.line(&format!("  Adapter: {adapter},"));
    for name in [
        "rust",
        "EmbeddingError",
        "resolveRetryPolicy",
        "defaultEmbeddingProfile",
        "deriveSpaceId",
        "resolveBatchLimits",
        "validateBatchResult",
        "defineEmbeddingProviderPlugin",
        "captureTransportConnection",
        "embeddingCatalogModelInfo",
        "endpointHeaders",
        "resolvedEmbeddingCatalogModelInfo",
        "transportJson",
    ] {
        module.line(&format!("  {name},"));
    }
    module.line("  defaultModels: undefined as readonly EmbeddingCatalogModel[] | undefined,");
    module.line("}");
}

pub(super) fn embedding_catalog(module: &mut Module, name: &str, dispatch: &str, operation: &str) {
    module.line("/** Default catalog for the embedding route. */");
    module.line(&format!(
        "export const {name}: readonly EmbeddingCatalogModel[] = {dispatch}({}, undefined, [])",
        super::super::quote(operation)
    ));
    module.line(&format!("hooks.defaultModels = {name}"));
}

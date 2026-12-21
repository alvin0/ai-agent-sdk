use crate::facades::{Module, quote};

pub(super) struct RuntimeSlot {
    pub(super) ty: &'static str,
    pub(super) backend_ty: &'static str,
    pub(super) getter: &'static str,
    pub(super) require: &'static str,
    pub(super) missing: &'static str,
    pub(super) install_checks: &'static [&'static str],
    pub(super) has_finalize_option: bool,
    pub(super) untyped_binding: bool,
}

impl RuntimeSlot {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            ty,
            backend_ty,
            getter,
            require,
            missing,
            install_checks,
            has_finalize_option,
            untyped_binding,
        } = self;
        module.line(&format!(
            "let current: {{ readonly backend: {backend_ty}; readonly binding: {ty} }} | undefined"
        ));
        module.line("");
        module.line(&format!("export function {getter}(): {ty} | undefined {{"));
        module.line("  return current?.binding");
        module.line("}");
        module.line("");
        module.line(&format!("export function {require}(): {ty} {{"));
        module.line(&format!(
            "  if (current === undefined) throw new Error({})",
            quote(missing)
        ));
        module.line("  return current.binding");
        module.line("}");
        module.line("");
        module.line(&format!(
            "export function rustRuntimeBackend(): {backend_ty} | undefined {{"
        ));
        module.line("  return current?.backend");
        module.line("}");
        module.line("");
        let finalize = if has_finalize_option {
            ", _canFinalizeWasm?: boolean"
        } else {
            ""
        };
        let input_type = if untyped_binding { "unknown" } else { ty };
        module.line(&format!(
            "export function installRustRuntime(backend: {backend_ty}, binding: {input_type}{finalize}): boolean {{"
        ));
        module.line("  if (current?.backend === 'native') return true");
        let candidate = if untyped_binding {
            module.line("  if (typeof binding !== 'object' || binding === null) return false");
            module.line(&format!("  const candidate = binding as Partial<{ty}>"));
            "candidate"
        } else {
            "binding"
        };
        for key in install_checks {
            module.line(&format!("  if (typeof {candidate}.{key} !== 'function') return false"));
        }
        let value = if untyped_binding {
            format!("{candidate} as {ty}")
        } else {
            candidate.to_owned()
        };
        module.line(&format!("  current = {{ backend, binding: {value} }}"));
        module.line("  return true");
        module.line("}");
    }
}

pub(super) struct SymbolBinding {
    pub(super) accessor: &'static str,
    pub(super) owner: &'static str,
    pub(super) symbol: &'static str,
    pub(super) ty: &'static str,
    pub(super) missing: &'static str,
    pub(super) required_method: Option<&'static str>,
    pub(super) reflect: bool,
    pub(super) exported: bool,
}

impl SymbolBinding {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            accessor,
            owner,
            symbol,
            ty,
            missing,
            required_method,
            reflect,
            exported,
        } = self;
        let export = if exported { "export " } else { "" };
        module.line(&format!("{export}function {accessor}(): {ty} {{"));
        let key = quote(symbol);
        let read = if reflect {
            format!("Reflect.get({owner}, Symbol.for({key})) as {ty} | undefined")
        } else {
            format!("({owner} as unknown as Record<symbol, {ty} | undefined>)[Symbol.for({key})]")
        };
        module.line(&format!("  const binding = {read}"));
        let condition = match required_method {
            Some(method) => format!("typeof binding?.{method} !== 'function'"),
            None => "binding === undefined".to_owned(),
        };
        module.line(&format!("  if ({condition}) throw new Error({})", quote(missing)));
        module.line("  return binding");
        module.line("}");
        module.line("");
    }
}

pub(super) fn json_call(module: &mut Module, name: &str, accessor: &str, binding: &str, readonly_args: bool) {
    let readonly = if readonly_args { "readonly " } else { "" };
    module.line(&format!(
        "export function {name}<T>(operation: string, ...args: {readonly}unknown[]): T {{"
    ));
    module.line(&format!(
        "  return JSON.parse({accessor}().{binding}(operation, JSON.stringify(args))) as T"
    ));
    module.line("}");
    module.line("");
}

pub(super) fn async_value(
    module: &mut Module,
    name: &str,
    accessor: &str,
    binding: &str,
    signature: crate::facades::Signature,
) {
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export async function {name}{signature} {{"));
    module.line(&format!("  return await {accessor}().{binding}({args}) as T"));
    module.line("}");
    module.line("");
}

pub(super) fn packet_call(module: &mut Module, name: &str, accessor: &str, family: &str, hooks: &str) {
    module.line(&format!(
        "function {name}<T>(operation: string, ...args: unknown[]): T {{"
    ));
    module.line(&format!("  const {{ glue, policy }} = {accessor}()"));
    module.line(&format!(
        "  return glue({}, [operation, args], {{ ...{hooks}, policy }}) as T",
        quote(family)
    ));
    module.line("}");
}

pub(super) fn attach(module: &mut Module, owner: &str, symbol: &str, value: &str) {
    module.line(&format!(
        "Object.defineProperty({owner}, Symbol.for({}), {{ value: {value} }})",
        quote(symbol)
    ));
}

pub(super) fn attach_bridge(module: &mut Module, owner: &str, symbol: &str, accessor: &str, binding: &str) {
    module.line(&format!(
        "Object.defineProperty({owner}, Symbol.for({}), {{",
        quote(symbol)
    ));
    module.line("  value: (method: string, args: readonly unknown[], hooks: object): unknown =>");
    module.line(&format!("    {accessor}().{binding}(method, args, hooks),"));
    module.line("})");
}

/// A runtime whose method shape is checked each time it is retrieved.
pub(super) struct RuntimeAccessor {
    pub(super) ty: &'static str,
    pub(super) backend: &'static str,
    pub(super) get: &'static str,
    pub(super) require: &'static str,
    pub(super) required_methods: &'static [&'static str],
    pub(super) error: &'static str,
}

impl RuntimeAccessor {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            ty,
            backend,
            get,
            require,
            required_methods,
            error,
        } = self;
        module.line(&format!(
            "let current: {{ readonly backend: {backend}; readonly binding: {ty} }} | undefined"
        ));
        module.line("");
        module.line(&format!("export function {get}(): {ty} | undefined {{"));
        module.line("  return current?.binding");
        module.line("}");
        module.line("");
        let missing = required_methods
            .iter()
            .map(|method| format!("typeof binding?.{method} !== 'function'"))
            .collect::<Vec<_>>()
            .join(" || ");
        module.line(&format!("export function {require}(): {ty} {{"));
        module.line("  const binding = current?.binding");
        module.line(&format!("  if ({missing}) throw new Error({})", quote(error)));
        module.line("  return binding");
        module.line("}");
        module.line("");
        module.line(&format!(
            "export function rustRuntimeBackend(): {backend} | undefined {{"
        ));
        module.line("  return current?.backend");
        module.line("}");
        module.line("");
        module.line(&format!(
            "export function installRustRuntime(backend: {backend}, binding: {ty},"
        ));
        module.line("  _canFinalizeWasm = typeof FinalizationRegistry === 'function'): void {");
        module.line("  if (current?.backend === 'native') return");
        module.line("  current = { backend, binding }");
        module.line("}");
        module.line("");
    }
}

pub(super) fn json_result(module: &mut Module, name: &str, accessor: &str, binding: &str, error: &str) {
    module.line(&format!(
        "export function {name}<T>(operation: string, input: unknown): T {{"
    ));
    module.line(&format!(
        "  const reply = JSON.parse({accessor}().{binding}(operation, JSON.stringify(input))) as"
    ));
    module.line("    { Ok: T } | { Err: { name: string; message: string } }");
    module.line("  if ('Ok' in reply) return reply.Ok");
    module.line(&format!("  throw {error}(reply.Err)"));
    module.line("}");
    module.line("");
}

pub(super) fn value_dispatch(module: &mut Module, name: &str, accessor: &str, binding: &str) {
    module.line(&format!(
        "export function {name}<T>(operation: string, input: unknown): T {{"
    ));
    module.line(&format!("  return {accessor}().{binding}(operation, input) as T"));
    module.line("}");
    module.line("");
}

pub(super) fn nested_dispatch(
    module: &mut Module,
    name: &str,
    accessor: &str,
    binding: &str,
    family: &str,
    error: &str,
) {
    module.line(&format!(
        "export function {name}<T>(operation: string, args: unknown[], hooks: object): T {{"
    ));
    module.line(&format!("  const {{ {binding} }} = {accessor}()"));
    module.line(&format!(
        "  if (typeof {binding} !== 'function') throw new Error({})",
        quote(error)
    ));
    module.line(&format!(
        "  return {binding}({}, [[operation, args]], hooks) as T",
        quote(family)
    ));
    module.line("}");
}

use super::{
    super::{Module, quote},
    shapes::{Signature, symbol_lookup},
};

const SDK_SYMBOL: &str = "@alvin0/ai-agent-sdk/node-package-bridge";

pub(super) fn factory(module: &mut Module, name: &str, exported: bool, package: &str, result: &str) {
    let visibility = if exported { "export " } else { "" };
    let message = format!("The {package} package requires the core Rust runtime");
    module.line(&format!("{visibility}function {name}(): {result} {{"));
    module.line(&format!("  type Factory = (name: string) => {result}"));
    symbol_lookup(module, "ModelAdapter", SDK_SYMBOL, "Factory", &message);
    module.line(&format!("  return capability({})", quote(package)));
    module.line("}");
}

pub(super) enum CallbackArguments {
    Ordered,
    MapOptions,
}

pub(super) struct BridgeMethod {
    pub name: &'static str,
    pub method: &'static str,
    pub prefix: Option<&'static str>,
    pub visibility: bool,
    pub factory: &'static str,
    pub signature: Signature,
    pub args: CallbackArguments,
}

impl BridgeMethod {
    pub(super) fn emit(self, module: &mut Module) {
        let exported = if self.visibility { "export " } else { "" };
        let name = self.name;
        let signature = self.signature.render(module);
        let entry = self.factory;
        let method = self.method;
        let mut args = self
            .signature
            .params
            .iter()
            .map(|param| param.name.to_owned())
            .collect::<Vec<_>>();
        if let Some(operation) = args.first_mut()
            && let Some(prefix) = self.prefix
        {
            *operation = format!("{} + {operation}", quote(prefix));
        }
        if matches!(self.args, CallbackArguments::MapOptions)
            && let Some(callbacks) = args.get_mut(2)
        {
            *callbacks = format!("{{ {callbacks} }}");
        }
        let args = args.join(", ");
        module.line(&format!("{exported}function {name}{signature} {{"));
        module.line(&format!("  return {entry}().{method}({args})"));
        module.line("}");
    }
}

pub(super) struct LazyFunction {
    pub name: &'static str,
    pub signature: Signature,
    pub function_type: &'static str,
    pub binding: &'static str,
    pub initializer: &'static str,
    pub hooks: &'static str,
}

impl LazyFunction {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            signature,
            function_type,
            binding,
            initializer,
            hooks,
        } = self;
        let declaration = signature.render(module);
        let args = signature.arguments();
        module.line(&format!("let implementation: {function_type} | undefined"));
        module.line(&format!("export async function {name}{declaration} {{"));
        module.line(&format!(
            "  implementation ??= {binding}({}, [], {hooks}()) as {function_type}",
            quote(initializer)
        ));
        module.line(&format!("  return implementation<T>({args})"));
        module.line("}");
    }
}
pub(super) fn sdk_glue(module: &mut Module, package: &str, exported: bool, pass_runtime: bool) {
    let message = format!("The {package} package requires the core Rust runtime");
    let visibility = if exported { "export " } else { "" };
    module.line(&format!(
        "{visibility}function nodeGlue<T>(operation: string, args: readonly unknown[], hooks: object): T {{"
    ));
    module.line(
        "  type Factory = (name: string) => { glue?: (method: string, args: readonly unknown[], hooks: object) => T }",
    );
    symbol_lookup(
        module,
        "ModelAdapter",
        "@alvin0/ai-agent-sdk/node-package-bridge",
        "Factory",
        &message,
    );
    module.line(&format!("  const runtime = capability({})", quote(package)));
    module.line("  const { glue } = runtime");
    module.line(&format!(
        "  if (typeof glue !== 'function') throw new Error({})",
        quote(&message)
    ));
    let hooks = if pass_runtime { "{ ...hooks, runtime }" } else { "hooks" };
    module.line(&format!("  return glue(operation, args, {hooks})"));
    module.line("}");
}

pub(super) fn namespaced_policy(module: &mut Module, package: &str, namespace: &str) {
    let message = format!("The {package} package requires the core Rust runtime");
    module.line("export function policy<T>(operation: string, input: object): T {");
    module.line("  type Factory = (name: string) => { policy<T>(operation: string, input: object): T }");
    symbol_lookup(
        module,
        "ModelAdapter",
        "@alvin0/ai-agent-sdk/node-package-bridge",
        "Factory",
        &message,
    );
    module.line(&format!(
        "  return capability({}).policy({}, input)",
        quote(package),
        format_args!("{} + operation", quote(namespace))
    ));
    module.line("}");
}

pub(super) fn checked_glue(module: &mut Module, factory: &str, message: &str) {
    module.line("export function nodeGlue(operation: string, args: unknown[], hooks: object): unknown {");
    module.line(&format!("  const {{ glue }} = {factory}()"));
    module.line(&format!(
        "  if (typeof glue !== 'function') throw new Error({})",
        quote(message)
    ));
    module.line("  return glue(operation, args, hooks)");
    module.line("}");
}

pub(super) fn contextual_policy(
    module: &mut Module,
    name: &str,
    entry: &str,
    namespace: &str,
    context_key: &str,
    signature: &Signature,
) {
    let declaration = signature.render(module);
    module.line(&format!("export function {name}{declaration} {{"));
    module.line(&format!(
        "  return {entry}({} + operation, {{ {context_key}, ...input }}, effect)",
        quote(namespace)
    ));
    module.line("}");
}

pub(super) fn nonfinite_number(module: &mut Module, name: &str, signature: &Signature) {
    let declaration = signature.render(module);
    module.line(&format!("export function {name}{declaration} {{"));
    module.line("  return typeof value === 'number' && !Number.isFinite(value) ? String(value) : value");
    module.line("}");
}

pub(super) struct PolicyFault<'a> {
    pub entry: &'a str,
    pub namespace: &'a str,
    pub field: &'a str,
    pub error: &'a str,
    pub operations: &'a [&'a str],
}

impl PolicyFault<'_> {
    pub(super) fn emit(&self, module: &mut Module, signature: &Signature) {
        let signature = signature.render(module);
        let Self {
            entry,
            namespace,
            field,
            error,
            operations,
        } = self;
        let namespace = quote(namespace);
        let actions = operations
            .iter()
            .map(|value| quote(value))
            .collect::<Vec<_>>()
            .join(", ");
        module.line(&format!("const faultOperations = new Set([{actions}])"));
        module.line(&format!("export function policy{signature} {{"));
        module.line(&format!(
            "  const result = {entry}().policy<T | {{ {field}: string }}>({namespace} + operation, input, effect)"
        ));
        module.line(&format!(
            "  if (faultOperations.has(operation) && result && typeof result === 'object' && {} in result) {{",
            quote(field)
        ));
        module.line(&format!("    throw new {error}(result.{field} as string)"));
        module.line("  }");
        module.line("  return result as T");
        module.line("}");
    }
}

pub(super) fn serialized_policy(
    module: &mut Module,
    name: &str,
    entry: &str,
    operation: &str,
    signature: &Signature,
    omit: &str,
    record: &str,
    fields: &[&str],
) {
    let signature = signature.render(module);
    let fields = fields.join(", ");
    let operation = quote(operation);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  const {{ {omit}: _excluded, ...{record} }} = input"));
    module.line(&format!(
        "  return JSON.stringify({entry}({operation}, {{ {fields} }}))"
    ));
    module.line("}");
}

pub(super) fn diagnostic_policy(
    module: &mut Module,
    name: &str,
    entry: &str,
    operation: &str,
    signature: &Signature,
    fields: &[&str],
) {
    let signature = signature.render(module);
    let operation = quote(operation);
    let fields = fields.join(", ");
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return {entry}({operation}, {{ {fields} }}, (_, value) => diagnostic?.(value))"
    ));
    module.line("}");
}

pub(super) fn object_guard(module: &mut Module, name: &str, ty: &str) {
    module.line(&format!("export function {name}(value: unknown): value is {ty} {{"));
    module.line("  return typeof value === 'object' && value !== null && !Array.isArray(value)");
    module.line("}");
}

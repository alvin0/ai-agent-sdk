use super::super::{Module, Signature, quote};

pub(super) fn identity_marker(module: &mut Module, mark: &str, contains: &str) {
    module.line("const marked = new WeakSet<object>()");
    module.line(&format!("export function {mark}(owner: object): void {{"));
    module.line("  marked.add(owner)");
    module.line("}");
    module.line(&format!("export function {contains}(owner: object): boolean {{"));
    module.line("  return marked.has(owner)");
    module.line("}");
}

pub(super) fn forward_iterator(module: &mut Module, name: &str, signature: Signature, entry: &str) {
    let arguments = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export async function* {name}{signature} {{"));
    module.line(&format!("  yield* {entry}({arguments})"));
    module.line("}");
}

pub(super) fn branded_definition(
    module: &mut Module,
    define: &str,
    predicate: &str,
    input: &str,
    output: &str,
    define_operation: &str,
    predicate_operation: &str,
) {
    module.line("const state = {}");
    module.line(&format!(
        "export function {predicate}<Dialect extends object>(value: unknown): value is {output}<Dialect> {{"
    ));
    module.line(&format!(
        "  return requireProviderHttpRuntime().glue({}, [value, state], {{}}) as boolean",
        quote(predicate_operation)
    ));
    module.line("}");
    module.line("/** Stamp a wire protocol and retain the receivers of its executable properties. */");
    module.line(&format!(
        "export function {define}<Dialect extends object>(definition: {input}<Dialect>): {output}<Dialect> {{"
    ));
    module.line("  const runtime = requireProviderHttpRuntime()");
    module.line(&format!(
        "  return runtime.glue({}, [definition, state], (runtime.plainData as {{ dictionaries: object }})?.dictionaries) as {output}<Dialect>",
        quote(define_operation)
    ));
    module.line("}");
}

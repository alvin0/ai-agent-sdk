use super::{Module, Signature, Type, quote};

pub(in crate::facades) fn require_members(
    module: &mut Module,
    name: &str,
    loader: &str,
    result: &str,
    members: &[&str],
    error: &str,
) {
    module.line(&format!("export function {name}(): {result} {{"));
    module.line(&format!("  const runtime = {loader}()"));
    let missing = members
        .iter()
        .map(|member| format!("!runtime.{member}"))
        .collect::<Vec<_>>()
        .join(" || ");
    module.line(&format!(
        "  if (!runtime || {missing}) throw new Error({})",
        quote(error)
    ));
    module.line(&format!("  return runtime as {result}"));
    module.line("}");
}

pub(in crate::facades) fn require_policy(
    module: &mut Module,
    name: &str,
    signature: Signature,
    loader: &str,
    binding: &str,
    runner: &str,
    error: &str,
) {
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  const runtime = {loader}()"));
    module.line(&format!(
        "  if (typeof runtime?.{binding} !== 'function') throw new Error({})",
        quote(error)
    ));
    module.line(&format!("  return {runner}(runtime.{binding}, {args})"));
    module.line("}");
}

pub(in crate::facades) fn numeric_lookup(
    module: &mut Module,
    name: &str,
    signature: Signature,
    loader: &str,
    operation: &str,
    table: &str,
) {
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return {loader}().{operation}({table}[operation], index => Number(facts[index]!()))"
    ));
    module.line("}");
}

pub(in crate::facades) fn local_opcodes(module: &mut Module, name: &str, values: &[(&str, u32)]) {
    module.line(&format!("const {name} = {{"));
    for (name, value) in values {
        module.line(&format!("  {name}: {value},"));
    }
    module.line("} as const");
}

pub(in crate::facades) fn lazy_resource(
    module: &mut Module,
    storage: &str,
    reader: &str,
    loader: &str,
    operation: &str,
) {
    module.line(&format!("let {storage}: unknown"));
    module.line(&format!("function {reader}() {{"));
    module.line(&format!(
        "  return {storage} ??= {loader}().coreJsGlue({}, [])",
        quote(operation)
    ));
    module.line("}");
}

pub(in crate::facades) fn json_state_factory(
    module: &mut Module,
    name: &str,
    loader: &str,
    binding: &str,
    constructor_args: &str,
    signature: Signature,
    error: &str,
) {
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  const {{ {binding} }} = {loader}()"));
    module.line(&format!(
        "  if (typeof {binding} !== 'function') throw new Error({})",
        quote(error)
    ));
    module.line(&format!("  const handle = new {binding}({constructor_args})"));
    module.line("  return <T>(operation: string, input: unknown = null): T =>");
    module.line("    JSON.parse(handle.apply(operation, JSON.stringify(input) ?? 'null')) as T");
    module.line("}");
}

pub(in crate::facades) fn construct_and_call(
    module: &mut Module,
    name: &str,
    signature: Signature,
    class: &str,
    capture: &str,
    method: &str,
) {
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  return new {class}({capture}({args})).{method}()"));
    module.line("}");
}

pub(in crate::facades) fn construct_fault(
    module: &mut Module,
    name: &str,
    signature: Signature,
    class: &str,
    facts: &[(&str, bool)],
    retain_fault: bool,
    exported: bool,
) {
    let input = signature.arguments();
    let signature = signature.render(module);
    let mut args = facts
        .iter()
        .map(|(fact, required)| {
            let required = if *required { "!" } else { "" };
            format!("{input}.{fact}{required}")
        })
        .collect::<Vec<_>>();
    if retain_fault {
        args.push(input);
    }
    let args = args.join(", ");
    let prefix = if exported { "export " } else { "" };
    module.line(&format!("{prefix}function {name}{signature} {{"));
    module.line(&format!("  return new {class}({args})"));
    module.line("}");
}

pub(in crate::facades) fn weak_brand(
    module: &mut Module,
    guard: &str,
    class: &str,
    factory: &str,
    signature: Signature,
    entry: &str,
) {
    module.line(&format!("const prepared = new WeakSet<{class}>()"));
    module.line(&format!(
        "export function {guard}(value: {class}): boolean {{ return prepared.has(value) }}"
    ));
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export function {factory}{signature} {{"));
    module.line(&format!("  const result = {entry}({args})"));
    module.line("  prepared.add(result)");
    module.line("  return result");
    module.line("}");
}

pub(in crate::facades) fn pull_async_iterator(module: &mut Module, name: &str, signature: Signature, item: Type) {
    let input = signature.arguments();
    let signature = signature.render(module);
    let item = item.render(&mut module.counts, 1, 0);
    module.line(&format!("export async function {name}{signature} {{"));
    module.line(&format!("  let value: {item}"));
    module.line("  try {");
    module.line(&format!("    const next = await {input}.next()"));
    module.line("    if (next.done === true) return { done: true, value: undefined }");
    module.line("    value = next.value");
    module.line("  } catch (error) {");
    module.line("    return { done: false, failed: true, value: error }");
    module.line("  }");
    module.line("  return { done: false, failed: false, value: await value }");
    module.line("}");
}

pub(in crate::facades) fn member_effect(
    module: &mut Module,
    name: &str,
    signature: Signature,
    bridge: &str,
    operation: &str,
    method: &str,
) {
    let args = signature.arguments();
    let params = signature.parameters(module);
    let mut names = args.splitn(2, ", ");
    let receiver = names.next().unwrap_or_default();
    let rest = names.next().unwrap_or_default();
    if bridge.is_empty() {
        module.line(&format!("const {name} = ({params}) => {receiver}.{method}({rest})"));
        return;
    }
    module.line(&format!(
        "const {name} = ({params}) => {bridge}({}, () => {receiver}.{method}({rest}))",
        quote(operation)
    ));
}

pub(in crate::facades) fn scalar_policy(
    module: &mut Module,
    name: &str,
    signature: Signature,
    policy: &str,
    operation: &str,
    scalar: &str,
) {
    let input = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return {policy}({}, {scalar}({input}) ?? null)",
        quote(operation)
    ));
    module.line("}");
}

pub(in crate::facades) fn guarded_capture(
    module: &mut Module,
    name: &str,
    signature: Signature,
    capture: super::Call,
    loader: &str,
    error: (&str, &str, &str),
) {
    let args = signature.arguments();
    let result = signature.result.render(&mut module.counts, 0, 0);
    let signature = signature.render(module);
    let (class, table, field) = error;
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  {loader}()"));
    module.line(&format!("  try {{ return {} }}", capture.render(&args, &result)));
    module.line(&format!("  catch {{ throw new {class}({table}.{field}) }}"));
    module.line("}");
}

pub(in crate::facades) fn frozen_property_policy(
    module: &mut Module,
    name: &str,
    signature: Signature,
    key_type: &str,
    policy: &str,
    operation: &str,
    scalar: &str,
) {
    let input = signature.arguments();
    let result = signature.result.render(&mut module.counts, 0, 0);
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return Object.freeze({policy}<{result}>({}, null, (_, key) => {scalar}({input}[key as keyof {key_type}])))",
        quote(operation)
    ));
    module.line("}");
}

pub(in crate::facades) fn deferred_iterable(
    module: &mut Module,
    name: &str,
    signature: Signature,
    factory: super::Call,
) {
    let args = signature.arguments();
    let result = signature.result.render(&mut module.counts, 0, 0);
    let signature = signature.render(module);
    let run = factory.render(&args, &format!("() => {result}"));
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  const run = {run}"));
    module.line("  return {");
    module.line("    async * [Symbol.asyncIterator]() {");
    module.line("      yield* run()");
    module.line("    },");
    module.line("  }");
    module.line("}");
}

pub(in crate::facades) fn optional_scalar_policy(
    module: &mut Module,
    name: &str,
    signature: Signature,
    entry: (&str, &str),
    scalar: &str,
    fault: &str,
) {
    let input = signature.arguments();
    let signature = signature.render(module);
    let (policy, operation) = entry;
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return {policy}({}, {input} === undefined ? null : {scalar}({input}) ?? false, undefined, {fault})",
        quote(operation)
    ));
    module.line("}");
}

pub(in crate::facades) fn guarded_author(
    module: &mut Module,
    name: &str,
    signature: Signature,
    loader: &str,
    capture: (&str, &str, &str),
    invalid: &str,
) {
    let input = signature.arguments();
    let signature = signature.render(module);
    let (object, metadata, author) = capture;
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  {loader}()"));
    module.line("  try {");
    module.line(&format!("    const source = {object}({input})"));
    module.line(&format!("    return {author}(source, {metadata}(source))"));
    module.line(&format!("  }} catch {{ throw {invalid}() }}"));
    module.line("}");
}

pub(in crate::facades) enum PropertyFact<'a> {
    Present,
    Scalar(&'a str, &'a [&'a str]),
    Object(&'a [&'a str]),
    Callable(&'a [&'a str]),
}

impl PropertyFact<'_> {
    fn render(&self, input: &str) -> String {
        let path = |keys: &[&str]| format!("{input}!.{}", keys.join("."));
        match self {
            Self::Present => format!("{input} !== undefined"),
            Self::Scalar(helper, keys) => format!("{helper}({})", path(keys)),
            Self::Object(keys) => {
                let value = path(keys);
                format!("{value} !== null && typeof {value} === 'object'")
            }
            Self::Callable(keys) => format!("typeof {} === 'function'", path(keys)),
        }
    }
}

pub(in crate::facades) fn validate_capabilities(
    module: &mut Module,
    name: &str,
    signature: Signature,
    policy: (&str, &str, &str),
    facts: &[(&str, PropertyFact<'_>)],
    fallback: PropertyFact<'_>,
) {
    let input = signature.arguments();
    let signature = signature.render(module);
    let (entry, operation, fault) = policy;
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  {entry}({}, null, kind => {{", quote(operation)));
    module.line("    switch (kind) {");
    for (kind, fact) in facts {
        module.line(&format!("      case {}: return {}", quote(kind), fact.render(&input)));
    }
    module.line(&format!("      default: return {}", fallback.render(&input)));
    module.line("    }");
    module.line(&format!("  }}, {fault})"));
    module.line(&format!("  return {input}"));
    module.line("}");
}

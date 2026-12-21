use crate::facades::{Module, Signature, quote};
use crate::render::{Docs, Type, docs};

/// Host representations of a result already computed by a Rust operation.
#[derive(Clone, Copy)]
pub(super) enum ResultView {
    Plain,
    Frozen,
    DeepFrozen,
    Optional,
    OptionalDeepFrozen,
}

impl ResultView {
    fn expression(self, call: &str) -> String {
        match self {
            Self::Plain => call.to_owned(),
            Self::Frozen => format!("Object.freeze({call})"),
            Self::DeepFrozen => format!("freeze({call})"),
            Self::Optional => format!("{call} ?? undefined"),
            Self::OptionalDeepFrozen => format!("freeze({call}) ?? undefined"),
        }
    }
}

pub(super) struct Operation<'a> {
    pub(super) entry: &'a str,
    pub(super) name: &'a str,
    pub(super) operation: &'a str,
    pub(super) comments: Docs,
    pub(super) signature: Signature,
    pub(super) view: ResultView,
}

pub(super) enum Initializer {
    Binding(&'static str),
    Text(&'static str),
}

impl Operation<'_> {
    pub(super) fn emit(self, module: &mut Module) {
        self.emit_with_default(module, None);
    }

    pub(super) fn emit_await(self, module: &mut Module) {
        let Self {
            entry,
            name,
            operation,
            signature,
            ..
        } = self;
        let args = signature.arguments();
        let signature = signature.render(module);
        module.line(&format!("export async function {name}{signature} {{"));
        module.line(&format!("  await {entry}({}, {args})", quote(operation)));
        module.line("}");
        module.line("");
    }

    pub(super) fn emit_with_default(self, module: &mut Module, default: Option<Initializer>) {
        let Self {
            entry,
            name,
            operation,
            comments,
            signature,
            view,
        } = self;
        let comments = docs(comments, 0);
        if !comments.is_empty() {
            module.line(comments.trim_end());
        }
        let args = signature.arguments();
        let result = signature.result.render(&mut module.counts, 0, 0);
        let value = match view {
            ResultView::Optional | ResultView::OptionalDeepFrozen => format!("{result} | null"),
            _ => result.clone(),
        };
        let signature = match default {
            None => signature.render(module),
            Some(default) => {
                let params = signature.parameters(module);
                let default = match default {
                    Initializer::Binding(name) => name.to_owned(),
                    Initializer::Text(value) => quote(value),
                };
                format!("({params} = {default}): {result}")
            }
        };
        let call = format!("{entry}<{value}>({}, {args})", quote(operation));
        module.line(&format!("export function {name}{signature} {{"));
        module.line(&format!("  return {}", view.expression(&call)));
        module.line("}");
        module.line("");
    }
}

pub(super) fn constant(
    module: &mut Module,
    entry: &str,
    name: &str,
    operation: &str,
    comments: Docs,
    ty: Type,
    view: ResultView,
) {
    let comments = docs(comments, 0);
    if !comments.is_empty() {
        module.line(comments.trim_end());
    }
    let ty = ty.render(&mut module.counts, 0, 0);
    let expression = view.expression(&format!("{entry}<{ty}>({})", quote(operation)));
    module.line(&format!("export const {name}: {ty} = {expression}"));
    module.line("");
}

/// A call packet for runtime methods that retain opaque JS values and callbacks.
pub(super) enum Glue<'a> {
    Function(&'a str),
    Method { accessor: &'a str, method: &'a str },
}

impl Glue<'_> {
    pub(super) fn emit(
        &self,
        module: &mut Module,
        name: &str,
        operation: &str,
        comments: Docs,
        signature: Signature,
        hooks: &str,
        async_fn: bool,
    ) {
        let comments = docs(comments, 0);
        if !comments.is_empty() {
            module.line(comments.trim_end());
        }
        let args = signature.arguments();
        let result = signature.result.render(&mut module.counts, 0, 0);
        let signature = signature.render(module);
        let prefix = if async_fn { "async " } else { "" };
        let command = quote(operation);
        let call = match self {
            Self::Function(entry) => format!("{entry}({command}, [{args}], {hooks})"),
            Self::Method { accessor, method } => {
                format!("{accessor}().{method}({command}, [{args}], {hooks}) as {result}")
            }
        };
        module.line(&format!("export {prefix}function {name}{signature} {{"));
        if result == "void" {
            module.line(&format!("  {call}"));
        } else {
            module.line(&format!("  return {call}"));
        }
        module.line("}");
        module.line("");
    }
}

pub(super) fn string_key(module: &mut Module, name: &str, entry: &str, operation: &str) {
    module.line(&format!(
        "export function {name}(value: unknown, label: string, byteLimit = false): string {{"
    ));
    module.line("  try {");
    module.line(&format!(
        "    return {entry}({}, typeof value === 'string' ? value : null, label, byteLimit)",
        quote(operation),
    ));
    module.line("  } catch (error) {");
    module.line(
        "    if (error instanceof Error && error.message.startsWith(label + ' ')) throw new TypeError(error.message)",
    );
    module.line("    throw error");
    module.line("  }");
    module.line("}");
}

pub(super) struct RuntimeGlue {
    pub(super) accessor: &'static str,
    pub(super) binding: &'static str,
    pub(super) name: &'static str,
    pub(super) operation: &'static str,
    pub(super) selector: Option<&'static str>,
    pub(super) hooks: &'static str,
    pub(super) members: &'static [&'static str],
    pub(super) signature: Signature,
}

impl RuntimeGlue {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            accessor,
            binding,
            name,
            operation,
            selector,
            hooks,
            members,
            signature,
        } = self;
        let properties = members
            .iter()
            .map(|key| format!("{key}: runtime.{key}"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = signature.arguments();
        let args = selector.map_or(args.clone(), |selector| format!("{}, {args}", quote(selector)));
        let result = signature.result.render(&mut module.counts, 0, 0);
        let signature = signature.render(module);
        module.line(&format!("export async function {name}{signature} {{"));
        module.line(&format!("  const runtime = {accessor}()"));
        module.line(&format!(
            "  return runtime.{binding}({}, [{args}], {{ ...{hooks}, {properties} }}) as {result}",
            quote(operation),
        ));
        module.line("}");
    }
}

impl Operation<'_> {
    pub(super) fn emit_arrow(self, module: &mut Module) {
        let Self {
            entry,
            name,
            operation,
            signature,
            ..
        } = self;
        let args = signature.arguments();
        let command = quote(operation);
        let args = if args.is_empty() {
            command
        } else {
            format!("{command}, {args}")
        };
        let signature = signature.render(module);
        module.line(&format!("export const {name} = {signature} => {entry}({args})"));
    }
}

pub(super) fn call_operation(
    module: &mut Module,
    entry: &str,
    name: &str,
    operation: &str,
    signature: Signature,
    async_fn: bool,
) {
    let args = signature.arguments();
    let signature = signature.render(module);
    let prefix = if async_fn { "async " } else { "" };
    module.line(&format!("export {prefix}function {name}{signature} {{"));
    module.line(&format!("  return {entry}({}, {args})", quote(operation)));
    module.line("}");
}

pub(super) fn assertion(module: &mut Module, name: &str, entry: &str, operation: &str) {
    module.line(&format!(
        "export function {name}(condition: unknown, message: string): asserts condition {{"
    ));
    module.line(&format!("  {entry}({}, condition, message)", quote(operation)));
    module.line("}");
}

pub(super) fn private_constant(module: &mut Module, entry: &str, name: &str, operation: &str, ty: Type) {
    let ty = ty.render(&mut module.counts, 0, 0);
    module.line(&format!("const {name} = {entry}<{ty}>({})", quote(operation)));
}

pub(super) fn constant_policy(
    module: &mut Module,
    name: &str,
    element: &str,
    operation: &str,
    comments: Docs,
    accessor: &str,
    binding: &str,
) {
    module.module_docs(comments);
    let call = format!("{accessor}().{binding}<{element}[]>({}, null)", quote(operation));
    module.line(&format!(
        "export const {name}: readonly {element}[] = Object.freeze({call})"
    ));
    module.line("");
}

use super::super::{Docs, Module, Signature, Type, quote};
use crate::render::docs;

pub(super) enum Arg {
    Ref(&'static str),
    Text(&'static str),
    Array(Vec<Self>),
    Record(Vec<(&'static str, Self)>),
}

impl Arg {
    fn render(self) -> String {
        match self {
            Self::Ref(name) => name.to_owned(),
            Self::Text(value) => quote(value),
            Self::Array(items) => format!("[{}]", arguments(items)),
            Self::Record(fields) if fields.is_empty() => "{}".to_owned(),
            Self::Record(fields) => format!(
                "{{ {} }}",
                fields
                    .into_iter()
                    .map(|(key, value)| format!("{key}: {}", value.render()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

fn arguments(args: Vec<Arg>) -> String {
    args.into_iter().map(Arg::render).collect::<Vec<_>>().join(", ")
}

pub(super) enum Target {
    Function(&'static str),
    Runtime {
        accessor: &'static str,
        method: &'static str,
    },
    CapturedRuntime {
        accessor: &'static str,
        method: &'static str,
    },
}

impl Target {
    fn expression(&self) -> String {
        match self {
            Self::Function(name) => (*name).to_owned(),
            Self::Runtime { accessor, method } => format!("{accessor}().{method}"),
            Self::CapturedRuntime { method, .. } => format!("runtime.{method}"),
        }
    }

    fn prepare(&self, module: &mut Module) {
        if let Self::CapturedRuntime { accessor, .. } = self {
            module.line(&format!("  const runtime = {accessor}()"));
        }
    }
}

pub(super) struct Call {
    pub name: &'static str,
    pub docs: Docs,
    pub signature: Signature,
    pub target: Target,
    pub args: Vec<Arg>,
    pub cast: bool,
    pub returns: bool,
}

pub(super) fn frozen_operation(module: &mut Module, name: &str, ty: &str, entry: &str, operation: &str) {
    module.line(&format!(
        "export const {name}: {ty} = Object.freeze({entry}<{ty}>({}, null))",
        quote(operation)
    ));
}

pub(super) fn export_number(module: &mut Module, name: &str, value: u64) {
    module.line(&format!("export const {name} = {value}"));
}

pub(super) fn initialize(module: &mut Module, method: &str) {
    module.line(&format!("{method}()"));
}

pub(super) fn inline_type_import(module: &mut Module, name: &str, path: &str) {
    module.line(&format!("import {{ type {name} }} from {}", quote(path)));
}

pub(super) fn nullable_operation(module: &mut Module, name: &str, operation: &str, arg: &str, ty: Type) {
    let ty = ty.render(&mut module.counts, 0, 0);
    module.line(&format!(
        "export function {name}({arg}: {ty} | undefined): {ty} | undefined {{"
    ));
    module.line(&format!(
        "  return operation<{ty} | null>({}, {arg}) ?? undefined",
        quote(operation)
    ));
    module.line("}");
}

impl Call {
    pub fn emit(self, module: &mut Module) {
        self.emit_body(module, "", vec![]);
    }

    pub fn emit_async(self, module: &mut Module, overloads: Vec<Signature>) {
        self.emit_body(module, "async ", overloads);
    }

    fn emit_body(self, module: &mut Module, prefix: &str, overloads: Vec<Signature>) {
        let Self {
            name,
            docs: comments,
            signature,
            target,
            args,
            cast,
            returns,
        } = self;
        let args = arguments(args);
        let cast = if cast {
            format!(" as {}", signature.result.render(&mut module.counts, 0, 0))
        } else {
            String::new()
        };
        if !comments.is_empty() {
            module.line(docs(comments, 0).trim_end());
        }
        for overload in overloads {
            let signature = overload.render(module);
            module.line(&format!("export function {name}{signature}"));
        }
        let signature = signature.render(module);
        let result = if returns { "return " } else { "" };
        module.line(&format!("export {prefix}function {name}{signature} {{"));
        target.prepare(module);
        module.line(&format!("  {result}{}({args}){cast}", target.expression()));
        module.line("}");
    }
}

pub(super) fn projected_packet(
    module: &mut Module,
    name: &str,
    signature: Signature,
    target: Target,
    operation: &str,
    source: &str,
    fields: &[&str],
) {
    let signature = signature.render(module);
    let fields = fields.join(", ");
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  const {{ {fields} }} = {source}"));
    target.prepare(module);
    module.line(&format!(
        "  return {}({}, {{ {fields} }})",
        target.expression(),
        quote(operation)
    ));
    module.line("}");
}

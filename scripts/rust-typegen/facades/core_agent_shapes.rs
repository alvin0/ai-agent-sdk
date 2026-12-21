use super::super::{Docs, Module, Signature, Type, quote};

#[derive(Clone, Copy)]
pub(super) enum Endpoint {
    Runtime(&'static str, &'static str),
    Bridge(&'static str),
}

impl Endpoint {
    pub(super) fn render(self) -> String {
        match self {
            Self::Runtime(loader, binding) => format!("{loader}().{binding}"),
            Self::Bridge(name) => name.to_owned(),
        }
    }
}

/// A slot in an existing Rust ABI. Host helpers only collect argument or
/// capability values. The Rust operation owns the decision and sequencing.
pub(super) enum Slot {
    Value(&'static str),
    Rest(&'static str),
    Label(&'static str),
    Capability(&'static str, &'static str),
    Capture(&'static str, &'static [&'static str]),
    Float64ArrayFrom(&'static str),
    Packet(&'static [Self]),
    Record(&'static [&'static str]),
}

impl Slot {
    pub(super) fn render(&self) -> String {
        match self {
            Self::Value(name) => (*name).to_owned(),
            Self::Rest(name) => format!("...{name}"),
            Self::Label(label) => quote(label),
            Self::Capability(loader, binding) => Endpoint::Runtime(loader, binding).render(),
            Self::Capture(helper, inputs) => format!("{helper}({})", inputs.join(", ")),
            Self::Float64ArrayFrom(input) => format!("Float64Array.from({input})"),
            Self::Packet(slots) => format!("[{}]", arguments(slots)),
            Self::Record(fields) => format!("{{ {} }}", fields.join(", ")),
        }
    }
}

pub(super) fn capture_intrinsics(module: &mut Module, name: &str, slots: &[(&str, &str, Option<&str>)]) {
    module.line(&format!("const {name} = {{"));
    for (key, global, member) in slots {
        let value = member.map_or_else(|| (*global).to_owned(), |member| format!("{global}.{member}"));
        module.line(&format!("  {key}: {value},"));
    }
    module.line("}");
}

pub(super) fn arguments(slots: &[Slot]) -> String {
    slots.iter().map(Slot::render).collect::<Vec<_>>().join(", ")
}

pub(super) enum ResultMode {
    Return,
    Ignore,
    Cast(Type),
    CastResult,
}

pub(super) struct Forward {
    pub name: &'static str,
    pub docs: Docs,
    pub signature: Signature,
    pub exported: bool,
    pub asynchronous: bool,
    pub endpoint: Endpoint,
    pub arguments: &'static [Slot],
    pub result: ResultMode,
    pub construct: bool,
}

pub(super) fn emit_forward(module: &mut Module, forward: Forward) {
    emit_forward_form(module, forward, false);
}

pub(super) fn emit_const_forward(module: &mut Module, forward: Forward) {
    emit_forward_form(module, forward, true);
}

fn emit_forward_form(module: &mut Module, forward: Forward, constant: bool) {
    let Forward {
        name,
        docs,
        signature,
        exported,
        asynchronous,
        endpoint,
        arguments: slots,
        result,
        construct,
    } = forward;
    let comments = super::super::docs(docs, 0);
    if !comments.is_empty() {
        module.line(comments.trim_end());
    }
    let cast = match &result {
        ResultMode::CastResult => Some(signature.result.render(&mut module.counts, 0, 0)),
        ResultMode::Cast(ty) => Some(ty.render(&mut module.counts, 0, 0)),
        _ => None,
    };
    let signature = signature.render(module);
    let visibility = if exported { "export " } else { "" };
    let prefix = if asynchronous { "async " } else { "" };
    let endpoint = endpoint.render();
    let args = arguments(slots);
    let call = if construct {
        format!("new ({endpoint})({args})")
    } else {
        format!("{endpoint}({args})")
    };
    let statement = if let Some(cast) = cast {
        format!("return {call} as {cast}")
    } else if matches!(result, ResultMode::Ignore) {
        call
    } else {
        format!("return {call}")
    };
    if constant {
        module.line(&format!("{visibility}const {name} = {prefix}{signature} => {{"));
    } else {
        module.line(&format!("{visibility}{prefix}function {name}{signature} {{"));
    }
    module.line(&format!("  {statement}"));
    module.line("}");
}

pub(super) fn export_number(module: &mut Module, name: &str, number: u32) {
    module.line(&format!("export const {name} = {number}"));
}

pub(super) fn const_identity(module: &mut Module, name: &str, param: &str, constraint: &str, argument: &str) {
    module.line(&format!(
        "export function {name}<const {param} extends {constraint}>({argument}: {param}): {param} {{"
    ));
    module.line(&format!("  return {argument}"));
    module.line("}");
}

pub(super) fn optional_mapped_array(module: &mut Module, name: &str, key: &str, keys: &str, item: &str) {
    module.line(&format!("export type {name} = {{"));
    module.line(&format!("  readonly [{key} in {keys}]?: readonly {item}<{key}>[]"));
    module.line("}");
}

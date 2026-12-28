use super::super::{Docs, Module, Signature, Type, docs, quote};
use crate::render::{Declaration, Item};

pub(super) enum Packet {
    Argument(&'static str),
    Operation(&'static str),
    Property(&'static str, &'static str),
    Hooks(&'static [(&'static str, Self)]),
    List(&'static [Self]),
    Spread(&'static str),
    Intrinsic(&'static [&'static str]),
    Pattern(&'static str),
    Factory(&'static str),
}

impl Packet {
    fn render(&self) -> String {
        match self {
            Self::Argument(name) => (*name).to_owned(),
            Self::Operation(name) => quote(name),
            Self::Property(object, name) => format!("{object}.{name}"),
            Self::Hooks(fields) => format!("{{ {} }}", hook_fields(fields, ", ")),
            Self::List(items) => format!("[{}]", arguments(items)),
            Self::Spread(name) => format!("...{name}"),
            Self::Intrinsic(path) => path.join("."),
            Self::Pattern(pattern) => format!("/{pattern}/"),
            Self::Factory(name) => format!("{name}()"),
        }
    }
}

fn hook_fields(fields: &[(&str, Packet)], separator: &str) -> String {
    fields
        .iter()
        .map(|(key, value)| match value {
            Packet::Argument(name) if key == name => (*key).to_owned(),
            Packet::Spread(_) => value.render(),
            _ => format!("{key}: {}", value.render()),
        })
        .collect::<Vec<_>>()
        .join(separator)
}

pub(super) fn arguments(values: &[Packet]) -> String {
    values.iter().map(Packet::render).collect::<Vec<_>>().join(", ")
}

#[derive(Clone, Copy)]
pub(super) enum Invoke {
    Glue(&'static str, &'static str),
    RuntimeHooks(&'static str, &'static str),
    Factory(&'static str, &'static str, &'static str),
    Local(&'static str),
    Constructor(&'static str, &'static str),
}

impl Invoke {
    fn render(self, values: &[Packet]) -> String {
        let args = arguments(values);
        match self {
            Self::Glue(runtime, operation) => format!("{runtime}().coreJsGlue({}, [{args}])", quote(operation)),
            Self::RuntimeHooks(_, operation) => format!("runtime.coreJsGlue({}, [{args}])", quote(operation)),
            Self::Factory(runtime, operation, ty) => {
                format!("{runtime}().coreJsGlue({}, [{args}]) as {ty}", quote(operation))
            }
            Self::Local(binding) => format!("{binding}({args})"),
            Self::Constructor(runtime, name) => format!("new ({runtime}().{name})({args})"),
        }
    }
}

pub(super) enum FunctionKind {
    Sync,
    Async,
    Local,
}

pub(super) fn forward(
    module: &mut Module,
    name: &str,
    kind: FunctionKind,
    signature: Signature,
    overloads: Vec<Signature>,
    comments: Docs,
    invocation: Invoke,
    values: &[Packet],
) {
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    for overload in overloads {
        let declaration = overload.render(module);
        module.line(&format!("export function {name}{declaration}"));
    }
    let annotation = signature.render(module);
    let prefix = match kind {
        FunctionKind::Sync => "export ",
        FunctionKind::Async => "export async ",
        FunctionKind::Local => "",
    };
    module.line(&format!("{prefix}function {name}{annotation} {{"));
    if let Invoke::RuntimeHooks(runtime, _) = invocation {
        module.line(&format!("  const runtime = {runtime}()"));
    }
    let call = invocation.render(values);
    if matches!(signature.result, Type::Name("void")) {
        module.line(&format!("  {call}"));
    } else if matches!(invocation, Invoke::Glue(..) | Invoke::RuntimeHooks(..)) {
        let result = signature.result.render(&mut module.counts, 0, 0);
        module.line(&format!("  return {call} as {result}"));
    } else {
        module.line(&format!("  return {call}"));
    }
    module.line("}");
}

pub(super) fn cached_factory(
    module: &mut Module,
    slot: &str,
    entry: &str,
    ty: &'static str,
    runtime: &'static str,
    operation: &'static str,
    values: &[Packet],
    params: &[&str],
    rest: bool,
) {
    let mut params = params.to_vec();
    let variadic;
    if rest && let Some(last) = params.last_mut() {
        variadic = format!("...{last}");
        *last = &variadic;
    }
    let args = params.join(", ");
    module.line(&format!("let {slot}: {ty} | undefined"));
    if let [Packet::Hooks(fields)] = values {
        module.line(&format!("const {entry}: {ty} = ({args}) =>"));
        module.line(&format!(
            "  ({slot} ??= {runtime}().coreJsGlue({}, [{{",
            quote(operation)
        ));
        module.line(&format!("    {},", hook_fields(fields, ",\n    ")));
        module.line(&format!("  }}]) as {ty})({args})"));
    } else {
        let factory = Invoke::Factory(runtime, operation, ty).render(values);
        module.line(&format!(
            "const {entry}: {ty} = ({args}) => ({slot} ??= {factory})({args})"
        ));
    }
}

pub(super) fn constant_hooks(module: &mut Module, name: &str, fields: &'static [(&'static str, Packet)], fresh: bool) {
    let hooks = Packet::Hooks(fields).render();
    let expression = if fresh { format!("() => ({hooks})") } else { hooks };
    module.line(&format!("const {name} = {expression}"));
}

pub(super) struct Decl<const ID: usize>;

pub(super) trait Schema<const ID: usize> {
    fn declaration() -> Item;
}

impl<const ID: usize> Declaration for Decl<ID>
where
    (): Schema<ID>,
{
    fn declaration() -> Item {
        <() as Schema<ID>>::declaration()
    }
}

pub(super) fn member(
    name: &'static str,
    ty: Type,
    optional: bool,
    format: crate::render::MemberFormat,
    docs: Docs,
) -> crate::render::Member {
    crate::render::Member {
        name,
        ty,
        optional,
        format,
        docs,
    }
}

pub(super) fn project(module: &mut Module, emit: fn(&mut Module)) {
    let mut schema = Module::default();
    emit(&mut schema);
    module.counts.escapes += schema.counts.escapes;
    module.counts.members += schema.counts.members;
    for line in schema.finish().lines() {
        if line != "// @generated section boundary" {
            module.line(line);
        }
    }
}

pub(super) fn argument(name: &'static str, ty: Type, optional: bool, rest: bool) -> crate::render::Argument {
    crate::render::Argument {
        name,
        ty,
        optional,
        rest,
    }
}

use super::{Docs, Module, Type, quote};
use crate::render::{Member, MemberFormat};

#[derive(Clone, Copy)]
pub(super) enum Binding {
    Value(&'static str),
    Type(&'static str),
}

pub(super) fn link(module: &mut Module, export: bool, bindings: &[Binding], path: &str) {
    let head = if export { "export" } else { "import" };
    if bindings.is_empty() {
        module.line(&format!("{head} * from {}", quote(path)));
        return;
    }
    let types_only = bindings.iter().all(|binding| matches!(binding, Binding::Type(_)));
    let head = if types_only {
        format!("{head} type")
    } else {
        head.to_owned()
    };
    let names = bindings
        .iter()
        .map(|binding| match binding {
            Binding::Type(name) if !types_only => format!("type {name}"),
            Binding::Value(name) | Binding::Type(name) => (*name).to_owned(),
        })
        .collect::<Vec<_>>();
    module.import(&head, &names.iter().map(String::as_str).collect::<Vec<_>>(), path);
}

pub(super) fn export_string(module: &mut Module, name: &str, value: &str) {
    module.line(&format!("export const {name} = {}", quote(value)));
}

pub(super) fn hooks(module: &mut Module, name: &str, keys: &[&str]) {
    module.line(&format!("const {name} = {{ {} }}", keys.join(", ")));
}

pub(super) fn export_typed_string(module: &mut Module, name: &str, ty: &str, value: &str) {
    module.line(&format!("export const {name}: {ty} = {}", quote(value)));
}

pub(super) fn export_frozen_strings(module: &mut Module, name: &str, entries: &[(&str, &str, &str)]) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for &(key, value, comment) in entries {
        module.line(&format!("  /** {comment} */"));
        module.line(&format!("  {key}: {},", quote(value)));
    }
    module.line("} as const)");
}

pub(super) fn field(name: &'static str, ty: Type, readonly: bool, optional: bool, docs: Docs) -> Member {
    let format = if readonly {
        MemberFormat::Readonly
    } else {
        MemberFormat::Mutable
    };
    Member {
        name,
        ty,
        optional,
        docs,
        format,
    }
}

pub(super) enum Hook {
    Text(&'static str, &'static str),
    Alias(&'static str, &'static str),
    Value(&'static str),
}

pub(super) fn emit_hooks(module: &mut Module, name: &str, hooks: &[Hook]) {
    module.line(&format!("const {name} = {{"));
    for hook in hooks {
        let property = match hook {
            Hook::Text(key, value) => format!("{key}: {}", quote(value)),
            Hook::Alias(key, value) => format!("{key}: {value}"),
            Hook::Value(key) => (*key).to_owned(),
        };
        module.line(&format!("  {property},"));
    }
    module.line("}");
}

pub(super) fn emit_frozen_table<T: std::fmt::Display>(
    module: &mut Module,
    name: &str,
    entries: impl Iterator<Item = (&'static str, T, bool)>,
) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for (key, value, widen) in entries {
        let annotation = if widen { " as number" } else { "" };
        module.line(&format!("  {key}: {value}{annotation},"));
    }
    module.line("} as const)");
}

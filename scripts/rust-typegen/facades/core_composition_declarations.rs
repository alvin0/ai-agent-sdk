use super::{Docs, Generic, Module, Type, docs};
use crate::render::{Member, facade_generics, render_members};

pub(in crate::facades) fn alias(module: &mut Module, kind: &str, bindings: &[(&str, &str, bool)], path: Option<&str>) {
    let types_only = bindings.iter().all(|binding| binding.2);
    let kind = if types_only {
        format!("{kind} type")
    } else {
        kind.to_owned()
    };
    let names = bindings
        .iter()
        .map(|(name, alias, typed)| {
            let prefix = if *typed && !types_only { "type " } else { "" };
            if name == alias {
                format!("{prefix}{name}")
            } else {
                format!("{prefix}{name} as {alias}")
            }
        })
        .collect::<Vec<_>>();
    module.link(&kind, &names.iter().map(String::as_str).collect::<Vec<_>>(), path);
}

pub(in crate::facades) fn declare_alias(
    module: &mut Module,
    exported: bool,
    name: &str,
    comments: Docs,
    generic: Vec<Generic>,
    ty: Type,
) {
    let prefix = if exported { "export " } else { "" };
    let generic = facade_generics(&generic, &mut module.counts);
    let ty = ty.render(&mut module.counts, 0, 0);
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    module.line(&format!("{prefix}type {name}{generic} = {ty}"));
}

pub(in crate::facades) fn declare_interface(
    module: &mut Module,
    exported: bool,
    name: &str,
    comments: Docs,
    generic: Vec<Generic>,
    bases: Vec<Type>,
    members: Vec<Member>,
) {
    let prefix = if exported { "export " } else { "" };
    let generic = facade_generics(&generic, &mut module.counts);
    let bases = bases
        .iter()
        .map(|base| base.render(&mut module.counts, 0, 0))
        .collect::<Vec<_>>();
    let bases = if bases.is_empty() {
        String::new()
    } else {
        format!(" extends {}", bases.join(", "))
    };
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    let members = render_members(&members, &mut module.counts, 1, false);
    if members.is_empty() {
        module.line(&format!("{prefix}interface {name}{generic}{bases} {{}}"));
    } else {
        module.line(&format!("{prefix}interface {name}{generic}{bases} {{"));
        module.line(members.trim_end());
        module.line("}");
    }
}

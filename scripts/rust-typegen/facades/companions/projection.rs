use crate::facades::{Docs, Module, Signature, docs, quote};

pub(super) enum Field {
    Value(&'static str),
    Lookup {
        name: &'static str,
        table: &'static str,
        key: &'static str,
    },
    Children(&'static str),
}

pub(super) struct TreeProjection {
    pub(super) name: &'static str,
    pub(super) entry: &'static str,
    pub(super) operation: &'static str,
    pub(super) input: &'static str,
    pub(super) default: &'static str,
    pub(super) signature: Signature,
    pub(super) comments: Docs,
    pub(super) fields: &'static [Field],
}

impl TreeProjection {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            entry,
            operation,
            input,
            default,
            signature,
            comments,
            fields,
        } = self;
        let params = signature.parameters(module);
        let result = signature.result.render(&mut module.counts, 0, 0);
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export function {name}({params} = {default}): {result} {{"));
        module.line(&format!(
            "  const result = {entry}<{result}>({}, {input})",
            quote(operation)
        ));
        module.line(&format!("  function rehydrate(value: {result}): {result} {{"));
        let properties = fields
            .iter()
            .filter_map(|field| match field {
                Field::Value(name) | Field::Children(name) => Some(*name),
                Field::Lookup { .. } => None,
            })
            .collect::<Vec<_>>()
            .join(", ");
        module.line(&format!("    const {{ {properties} }} = value"));
        for field in fields {
            if let Field::Children(name) = field {
                module.line(&format!("    const {name}View = Object.freeze({name}.map(rehydrate))"));
            }
        }
        module.line("    return Object.freeze({");
        for field in fields {
            let property = match field {
                Field::Value(name) => (*name).to_owned(),
                Field::Lookup { name, table, key } => format!("{name}: {table}[{key}]"),
                Field::Children(name) => format!("{name}: {name}View"),
            };
            module.line(&format!("      {property},"));
        }
        module.line("    })");
        module.line("  }");
        module.line("  return rehydrate(result)");
        module.line("}");
    }
}

pub(super) struct ControlledArray {
    pub(super) name: &'static str,
    pub(super) entry: &'static str,
    pub(super) operation: &'static str,
    pub(super) value: &'static str,
    pub(super) freeze_flag: &'static str,
    pub(super) items: &'static str,
    pub(super) items_type: crate::render::Type,
    pub(super) signature: Signature,
    pub(super) comments: Docs,
}

impl ControlledArray {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            entry,
            operation,
            value,
            freeze_flag,
            items,
            items_type,
            signature,
            comments,
        } = self;
        let signature = signature.render(module);
        let items_type = items_type.render(&mut module.counts, 0, 0);
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export function {name}{signature} {{"));
        let reply = format!("{{ {items}: {items_type}; {freeze_flag}: boolean }}");
        module.line(&format!(
            "  const {{ {items}, {freeze_flag} }} = {entry}<{reply}>({}, {value})",
            quote(operation),
        ));
        module.line(&format!("  if ({freeze_flag}) {{"));
        module.line(&format!("    Object.freeze({items}.at(-1))"));
        module.line(&format!("    Object.freeze({items})"));
        module.line("  }");
        module.line(&format!("  return {items}"));
        module.line("}");
        module.line("");
    }
}

pub(super) fn frozen_numeric_table(module: &mut Module, name: &str, ty: &str, fields: &[(&str, u32)]) {
    module.line(&format!("export const {name}: {ty} = Object.freeze({{"));
    for (key, value) in fields {
        module.line(&format!("  {key}: {value},"));
    }
    module.line("})");
    module.line("");
}

pub(super) fn alias_import(module: &mut Module, original: &str, alias: &str, path: &str) {
    module.import("import", &[&format!("{original} as {alias}")], path);
}

pub(super) fn namespace_import(module: &mut Module, name: &str, path: &str) {
    module.line(&format!("import * as {name} from {}", quote(path)));
}

pub(super) fn namespace_hooks(module: &mut Module, name: &str, members: &[(&str, &str, &str)]) {
    module.line(&format!("const {name} = {{"));
    for (key, owner, property) in members {
        module.line(&format!("  {key}: {owner}.{property},"));
    }
    module.line("}");
}

pub(super) fn individual_type_import(module: &mut Module, names: &[&str], path: &str) {
    let types = names.iter().map(|name| format!("type {name}")).collect::<Vec<_>>();
    module.import("import", &types.iter().map(String::as_str).collect::<Vec<_>>(), path);
}

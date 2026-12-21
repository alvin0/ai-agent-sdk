use crate::facades::{Docs, Module, Signature, docs, named, quote};
use crate::render::{Member, render_members};

pub(super) struct PacketMethod {
    pub(super) name: &'static str,
    pub(super) operation: &'static str,
    pub(super) signature: Signature,
    pub(super) overloads: Vec<Signature>,
    pub(super) getter: bool,
    pub(super) comments: Docs,
}

pub(super) enum PacketTag {
    Text(&'static str, &'static str, bool),
    Number(&'static str, u32),
}

pub(super) enum PacketKind {
    Flat,
    Prepared(&'static str),
    Receiver,
}

impl PacketKind {
    fn args(&self, args: &str) -> String {
        match self {
            Self::Flat | Self::Prepared(_) => format!("[this, {args}]"),
            Self::Receiver if args.is_empty() => "this".to_owned(),
            Self::Receiver => format!("this, [{args}]"),
        }
    }
}

pub(super) struct PacketClass {
    pub(super) name: &'static str,
    pub(super) contract: &'static str,
    pub(super) comments: Docs,
    pub(super) entry: &'static str,
    pub(super) tags: &'static [PacketTag],
    pub(super) packet: PacketKind,
    pub(super) fields: Vec<Member>,
    pub(super) constructor: Signature,
    pub(super) methods: Vec<PacketMethod>,
}

impl PacketClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            contract,
            comments,
            entry,
            tags,
            packet,
            fields,
            constructor,
            methods,
        } = self;
        module.module_docs(comments);
        module.line(&format!("export class {name} implements {contract} {{"));
        for tag in tags {
            let (key, value, narrow) = match tag {
                PacketTag::Text(key, value, narrow) => (*key, quote(value), *narrow),
                PacketTag::Number(key, value) => (*key, value.to_string(), true),
            };
            let narrow = if narrow { " as const" } else { "" };
            module.line(&format!("  readonly {key} = {value}{narrow}"));
        }
        let fields = render_members(&fields, &mut module.counts, 1, true);
        if !fields.is_empty() {
            module.line(fields.trim_end());
        }
        let params = constructor.parameters(module);
        let args = packet.args(&constructor.arguments());
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!("    {entry}('init', {args})"));
        module.line("  }");
        for PacketMethod {
            name,
            operation,
            signature,
            overloads,
            getter,
            comments,
        } in methods
        {
            let comments = docs(comments, 1);
            if !comments.is_empty() {
                module.line(comments.trim_end());
            }
            for overload in overloads {
                let overload = overload.render(module);
                module.line(&format!("  {name}{overload}"));
            }
            let params = signature.arguments();
            let args = packet.args(&params);
            let signature = signature.render(module);
            let prefix = if getter { "get " } else { "" };
            module.line(&format!("  {prefix}{name}{signature} {{"));
            if let PacketKind::Prepared(table) = packet {
                module.line(&format!("    const invoke = {table}.get(this)"));
                module.line(&format!("    if (invoke) return invoke({params})"));
            }
            module.line(&format!("    return {entry}({}, {args})", quote(operation)));
            module.line("  }");
        }
        module.line("}");
        module.line("");
    }
}

pub(super) fn bridge(module: &mut Module, name: &str, accessor: &str, binding: &str, hooks: &str) {
    module.line(&format!("function {name}<T>(operation: string, args: unknown[]): T {{"));
    module.line(&format!(
        "  return {accessor}().{binding}(operation, args, {hooks}) as T"
    ));
    module.line("}");
    module.line("");
}

pub(super) fn function(
    module: &mut Module,
    name: &str,
    comments: Docs,
    signature: Signature,
    entry: &str,
    operation: &str,
) {
    module.module_docs(comments);
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!("  return {entry}({}, [{args}])", quote(operation)));
    module.line("}");
    module.line("");
}

pub(super) fn constructor(params: Vec<crate::facades::Parameter>) -> Signature {
    Signature::new(params, named("void"))
}

pub(super) fn receiver_bridge(module: &mut Module, name: &str, accessor: &str, binding: &str, hooks: &str) {
    module.line(&format!(
        "function {name}<T>(operation: string, instance: object, args: unknown[] = []): T {{"
    ));
    module.line(&format!(
        "  return {accessor}().{binding}(operation, [instance, args], {hooks}) as T"
    ));
    module.line("}");
    module.line("");
}

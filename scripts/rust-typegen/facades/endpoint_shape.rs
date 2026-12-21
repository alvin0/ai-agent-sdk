use super::{Module, applied, field, named, quote};
use crate::render::{Argument, Declaration, Item, Type};

pub(super) struct EndpointBridge {
    pub(super) constructor: &'static str,
    pub(super) symbol: &'static str,
    pub(super) accessor: &'static str,
    pub(super) namespace: &'static str,
    pub(super) missing_runtime: &'static str,
    pub(super) fault_class: &'static str,
    pub(super) code_prefix: &'static str,
}

impl EndpointBridge {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            constructor,
            symbol,
            accessor,
            namespace,
            missing_runtime,
            fault_class,
            code_prefix,
        } = self;
        module.item::<Fault>();
        module.item::<Effects>();
        module.item::<Rehydrate>();
        module.item::<Runtime>();
        module.line(&format!("export function {accessor}(): Runtime {{"));
        module.line(&format!("  const key = Symbol.for({})", quote(symbol)));
        module.line(&format!(
            "  const runtime = ({constructor} as unknown as Record<symbol, Runtime | undefined>)[key]"
        ));
        module.line("  if (!runtime?.endpointPolicy || !runtime.endpointTask) {");
        module.line(&format!(
            "    throw new ModelError({}, 'TRANSPORT')",
            quote(missing_runtime)
        ));
        module.line("  }");
        module.line("  return runtime");
        module.line("}");
        module.line("export function policy<T>(operation: string, input: unknown = null, effects: Effects = {},");
        module.line("  scope?: { provider: string; model: string }): T {");
        let operation = quote(&format!("{namespace}."));
        module.line(&format!(
            "  return {accessor}().endpointPolicy({operation} + operation, input, effects, fault =>"
        ));
        module.line(&format!("    fault.type === {}", quote(fault_class)));
        module.line(&format!(
            "      ? new {fault_class}(fault.message, {} + fault.code, scope)",
            quote(code_prefix)
        ));
        module.line("      : undefined) as T");
        module.line("}");
    }
}

struct Fault;
impl Declaration for Fault {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "Fault",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: ["type", "message", "code"]
                .into_iter()
                .map(|key| field(key, named("string"), false, false, &[]))
                .collect(),
        }
    }
}

struct Effects;
impl Declaration for Effects {
    fn declaration() -> Item {
        let effect = Type::Callback(vec![arg("input", named("any"), false)], Box::new(named("unknown")));
        Item::Alias {
            exported: false,
            name: "Effects",
            docs: &[],
            generic: vec![],
            ty: applied("Readonly", vec![applied("Record", vec![named("string"), effect])]),
        }
    }
}

struct Rehydrate;
impl Declaration for Rehydrate {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Rehydrate",
            docs: &[],
            generic: vec![],
            ty: Type::Callback(vec![arg("error", named("Fault"), false)], Box::new(named("unknown"))),
        }
    }
}

struct Runtime;
impl Declaration for Runtime {
    fn declaration() -> Item {
        use crate::render::MemberFormat;
        let policy = vec![
            arg("operation", named("string"), false),
            arg("input", named("unknown"), false),
            arg("effects", named("Effects"), false),
            arg("rehydrate", named("Rehydrate"), true),
        ];
        let callback = Type::Callback(
            vec![
                arg("input", named("unknown"), false),
                arg("signal", named("AbortSignal"), false),
            ],
            Box::new(named("unknown")),
        );
        let host = Type::Object(vec![field(
            "callbacks",
            applied("ReadonlyMap", vec![named("string"), callback]),
            false,
            false,
            &[],
        )]);
        let task = vec![
            arg("input", named("unknown"), false),
            arg("host", host, false),
            arg("signal", named("AbortSignal"), true),
        ];
        let methods = ["endpointPolicy", "endpointTask"].into_iter().zip([
            (policy, named("unknown")),
            (task, applied("Promise", vec![named("unknown")])),
        ]);
        Item::Interface {
            exported: false,
            name: "Runtime",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: methods
                .map(|(name, (args, result))| crate::render::Member {
                    name,
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                    ty: Type::Callback(args, Box::new(result)),
                })
                .collect(),
        }
    }
}

fn arg(name: &'static str, ty: Type, optional: bool) -> Argument {
    Argument {
        name,
        ty,
        optional,
        rest: false,
    }
}

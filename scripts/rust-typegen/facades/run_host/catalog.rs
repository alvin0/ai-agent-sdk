//! Host callback presence is captured at admission. Session and turn
//! consumers observe properties in different orders and the caller journal
//! can itself require snapshots even when no user hook is installed.
use super::{Module, quote};

struct Hook {
    name: &'static str,
    /// A session treats null as no hook.
    nullable: bool,
}

const STEP: Hook = Hook {
    name: "beforeStep",
    nullable: true,
};
const END: Hook = Hook {
    name: "onTurnEnd",
    nullable: false,
};
const CHECKPOINT: Hook = Hook {
    name: "checkpoint",
    nullable: false,
};
const BATCH: Hook = Hook {
    name: "afterToolBatch",
    nullable: false,
};
const RECOVERY: Hook = Hook {
    name: "onTerminalRecovery",
    nullable: false,
};
const COMPLETION: Hook = Hook {
    name: "beforeCompletion",
    nullable: true,
};
const RETRY: Hook = Hook {
    name: "onRequestError",
    nullable: false,
};
const TURN: &[Hook] = &[STEP, RETRY, CHECKPOINT, BATCH, END, COMPLETION, RECOVERY];
const SESSION: &[Hook] = &[BATCH, STEP, COMPLETION, RECOVERY, END, CHECKPOINT, RETRY];

pub(super) fn hook_names() -> Vec<String> {
    TURN.iter().map(|h| quote(h.name)).collect()
}

pub(super) fn hooks(m: &mut Module) {
    m.import("import type", &["RunTurnOptions"], "../../agent/loop/turn/types.ts");
    m.import("import type", &["AgentSession"], "../../agent/define/session.ts");
    for (function, source, ty, hooks, external) in [
        ("turnHooks", "options", "RunTurnOptions", TURN, true),
        ("sessionHooks", "owner.options", "AgentSession", SESSION, false),
    ] {
        let argument = source.split('.').next().unwrap();
        let snapshot = if external { ", callerSnapshot: boolean" } else { "" };
        m.line(&format!("export function {function}({argument}: {ty}{snapshot}) {{"));
        m.line("  return {");
        for Hook { name, nullable } in hooks {
            let field = if *name == RECOVERY.name {
                "terminalRecovery"
            } else {
                name
            };
            let absent = if *nullable && !external {
                "!= null"
            } else {
                "!== undefined"
            };
            m.line(&format!("    {field}: {source}.hooks?.{name} {absent},"));
            if external && *name == CHECKPOINT.name {
                m.line("    callerSnapshot,");
            }
        }
        m.line("  }");
        m.line("}");
    }
}

struct Schema {
    accessor: &'static str,
    binding: &'static str,
    label: &'static str,
    toggle: Option<&'static str>,
}
const SCHEMAS: &[Schema] = &[
    Schema {
        accessor: "clarificationSchema",
        binding: "userInputToolSchema",
        label: "clarification",
        toggle: Some("interactive"),
    },
    Schema {
        accessor: "selfCheckSchema",
        binding: "deepToolSchema",
        label: "self-check",
        toggle: None,
    },
];
pub(super) fn schemas(m: &mut Module) {
    m.import("import type", &["ToolSchema"], "../../contract/index.ts");
    m.import("import", &["deepFreeze"], "../../primitives/index.ts");
    m.import("import", &["requireRustRuntime"], "../rust-runtime/index.ts");
    m.line("interface Binding {");
    for spec in SCHEMAS {
        m.line(&format!("  {}?({}): string", spec.binding, spec.args()));
    }
    m.line("}");
    for spec in SCHEMAS {
        let method = spec.accessor;
        let arg = spec.toggle.unwrap_or_default();
        let map = "new WeakMap<Binding, ToolSchema>()";
        let maps = if spec.toggle.is_some() {
            format!("[{map}, {map}] as const")
        } else {
            map.to_owned()
        };
        let index = if spec.toggle.is_some() {
            format!("[{arg} ? 1 : 0]")
        } else {
            String::new()
        };
        m.line(&format!("const {method}Cache = {maps}"));
        m.line(&format!("export function {method}({}): ToolSchema {{", spec.args()));
        m.line("  const binding = requireRustRuntime() as Binding");
        m.line(&format!("  const cache = {method}Cache{index}"));
        m.line("  const existing = cache.get(binding)");
        m.line("  if (existing !== undefined) return existing");
        m.line(&format!("  const encoded = binding.{}?.({arg})", spec.binding));
        m.line(&format!(
            "  if (encoded === undefined) throw new Error('Missing Rust {} schema binding')",
            spec.label
        ));
        m.line("  const schema = deepFreeze(JSON.parse(encoded) as ToolSchema)");
        m.line("  cache.set(binding, schema)");
        m.line("  return schema");
        m.line("}");
    }
}
impl Schema {
    fn args(&self) -> String {
        self.toggle.map(|key| format!("{key}: boolean")).unwrap_or_default()
    }
}

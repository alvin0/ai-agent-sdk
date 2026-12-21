//! Compile a capture for each fixed-width admission packet. The field order
//! comes from the portable crate. Optional gates describe getter visibility,
//! including repeated reads of the same property. There is no runtime walker.
use super::Module;

// The only unbounded admission input, queue length, stays on the live
// binding. All other facts have a finite domain. Evaluate every possible
// input in the same portable Rust implementation used by Cargo.
#[path = "../../../../rust/core/src/run_engine/host_plan.rs"]
#[allow(dead_code)] // Effect and model selectors now execute in the installed runtime.
pub(super) mod plan;

macro_rules! layout {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        #[allow(dead_code, non_upper_case_globals)]
        const $name: &[&str] = &[$(stringify!($field)),+];
    };
}
include!("../../../../rust/core/src/run_engine/host_facts.rs");

struct Capture {
    name: &'static str,
    inputs: &'static str,
    decide: fn(u32) -> u32,
    layout: &'static [&'static str],
    reads: &'static [(&'static str, &'static str, &'static str)],
    outputs: &'static [&'static str],
}

const CAPTURES: &[Capture] = &[
    Capture {
        name: "StreamEntry",
        inputs: "team: boolean, owner: AgentSession, runtime: boolean, lifecycle: boolean",
        decide: plan::stream_entry,
        layout: StreamEntry,
        reads: &[("programs", "!team", "owner.options.experimentalPrograms !== undefined")],
        outputs: &["independent", "seal", "track"],
    },
    Capture {
        name: "TurnEntry",
        inputs: "options: RunTurnOptions, programs: boolean, inline: boolean",
        decide: plan::turn_entry,
        layout: TurnEntry,
        reads: &[
            ("has_tools", "", "options.tools !== undefined"),
            (
                "standard",
                "has_tools && !programs",
                "Object.getPrototypeOf(options.tools) === ToolRegistry.prototype",
            ),
        ],
        outputs: &["dynamic", "inlineAgent"],
    },
    Capture {
        name: "SurfaceEntry",
        inputs: "mode: string, clarification: boolean",
        decide: plan::surface_entry,
        layout: SurfaceEntry,
        reads: &[
            ("basic", "", "mode === 'basic'"),
            ("interactive", "", "mode === 'deep-human-in-loop'"),
        ],
        outputs: &["check", "ask", "interactive"],
    },
];

pub(super) fn emit(m: &mut Module) {
    m.import("import type", &["AgentSession"], "../../agent/define/session.ts");
    m.import("import type", &["RunTurnOptions"], "../../agent/loop/turn/types.ts");
    m.import("import", &["ToolRegistry"], "../../agent/tool/registry.ts");
    use super::capture_tree::decision;
    super::lifetimes::emit(m);
    m.import("import type", &["Completion"], "./run-protocol.ts");
    decision(m, "instructionBase", "skills: boolean", ["skills"], plan::instruction_base);
    decision(
        m,
        "instructionSections",
        "team: boolean, overlay: boolean",
        ["team", "overlay"],
        plan::instruction_sections,
    );
    decision(
        m,
        "policyLifetime",
        "kind: string",
        ["kind === 'toolPolicy'", "kind === 'lifecycleAdmission'"],
        plan::policy_lifetime,
    );
    decision(
        m,
        "receiptScope",
        "scope: 'retain' | 'sequence' | 'model', reply: Completion",
        [
            "scope === 'model'", "scope === 'sequence'", "reply.kind === 'modelClosed'",
            "reply.kind === 'model' && reply.eof", "reply.kind === 'maintenanceComplete'", "reply.kind === 'failure'",
        ],
        plan::receipt_scope,
    );
    assert_eq!(plan::delivery([true, false, false, false]), "publish");
    assert_ne!(plan::team_close_default(0.0), 0);
    for c in CAPTURES {
        assert!(c.layout.len() <= 10 && c.outputs.len() <= 8);
        let rows = (0..1_u32 << c.layout.len())
            .map(|input| {
                let value = (c.decide)(input);
                assert!(value < 1 << c.outputs.len());
                value.to_string()
            })
            .collect::<Vec<_>>();
        m.line(&format!("const plans{} = new Uint8Array([", c.name));
        for chunk in rows.chunks(32) {
            m.line(&format!("  {},", chunk.join(", ")));
        }
        m.line("])");
        m.line(&format!("export function capture{}({}) {{", c.name, c.inputs));
        for (field, guard, read) in c.reads {
            assert!(c.layout.contains(field));
            let gate = if guard.is_empty() {
                String::new()
            } else {
                format!("({guard}) && ")
            };
            m.line(&format!("  const {field} = {gate}{read}"));
        }
        let bits = c
            .layout
            .iter()
            .enumerate()
            .map(|(i, key)| format!("({key} ? {} : 0)", 1_u32 << i))
            .collect::<Vec<_>>()
            .join(" | ");
        m.line(&format!("  const plan = plans{}[{bits}]!", c.name));
        m.line("  return {");
        for (i, key) in c.outputs.iter().enumerate() {
            m.line(&format!("    {key}: (plan & {}) !== 0,", 1_u32 << i));
        }
        m.line("  }");
        m.line("}");
    }
}

#[test]
fn emitted_tables_match_rust() {
    let mut module = Module::default();
    emit(&mut module);
    let text = module.finish();
    assert_ne!(plan::team_close_default(0.0), 0);
    for c in CAPTURES {
        let start = format!("const plans{} = new Uint8Array([", c.name);
        let rows = text.split_once(&start).unwrap().1.split_once("])").unwrap().0;
        let values: Vec<u32> = rows.split(',').map(str::trim).filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap()).collect();
        assert_eq!(values.len(), 1 << c.layout.len());
        for (mask, row) in values.iter().enumerate() {
            assert_eq!(*row, (c.decide)(u32::try_from(mask).unwrap()), "{} mask {mask}", c.name);
        }
    }
}

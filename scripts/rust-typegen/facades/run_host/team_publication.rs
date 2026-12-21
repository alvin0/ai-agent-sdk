//! Team publication order is part of the protocol. Declare fan-out once per
//! boundary, with typed sinks and no dynamic field or callback lookup.
use super::Module;

#[derive(Clone, Copy)]
enum Delivery {
    Each,
    Batch,
    Flag,
    Addressed,
    Entire,
}
use Delivery::*;

struct Publication {
    name: &'static str,
    packet: &'static str,
    sinks: &'static [(&'static str, Delivery, &'static str)],
}

const PUBLICATIONS: &[Publication] = &[
    Publication {
        name: "session",
        packet: "Update",
        sinks: &[
            ("admissions", Each, "admit"),
            ("timeline", Batch, "timeline"),
            ("progress", Batch, "progress"),
            ("members", Addressed, "reply"),
            ("woken", Addressed, "resume"),
            ("redirects", Each, "redirect"),
            ("", Entire, "wake"),
            ("ready", Each, "ready"),
        ],
    },
    Publication {
        name: "wake",
        packet: "LocalWakes",
        sinks: &[
            ("mail", Batch, "deliver"),
            ("cancelSetups", Each, "cancel"),
            ("prepareSetups", Each, "prepare"),
            ("removed", Each, "forget"),
            ("activations", Each, "activate"),
            ("wakeLead", Flag, "wakeLead"),
        ],
    },
    Publication {
        name: "closing",
        packet: "JoinSettlement",
        sinks: &[
            ("progress", Batch, "progress"),
            ("timeline", Each, "publish"),
            ("wakeLead", Flag, "wakeLead"),
        ],
    },
    Publication {
        name: "closed",
        packet: "JoinSettlement",
        sinks: &[
            ("progress", Batch, "progress"),
            ("timeline", Each, "publish"),
            ("removed", Each, "forget"),
            ("members", Each, "ready"),
        ],
    },
    Publication {
        name: "join",
        packet: "JoinPublication",
        sinks: &[("timeline", Each, "publish"), ("event", Batch, "publish")],
    },
];

pub(super) fn emit(m: &mut Module) {
    m.import(
        "import type",
        &["JoinPublication", "JoinSettlement", "LocalWakes", "Update"],
        "./run-team-wire.ts",
    );
    m.import("import type", &["LeadJoinCapabilities"], "./run-lead-synthesis.ts");
    for Publication { name, packet, sinks } in PUBLICATIONS {
        let session = *name == "session";
        let sink = if *name == "wake" || session {
            let ty = format!("{packet}Sinks");
            m.line(&format!("export interface {ty} {{"));
            for (field, kind, method) in *sinks {
                let column = format!("NonNullable<{packet}['{field}']>");
                let args = match kind {
                    Each => format!("value: {column}[number]"),
                    Batch => format!("value: {column}, packet: {packet}"),
                    Addressed => format!("...pair: {column}[number]"),
                    Flag => String::new(),
                    Entire => "packet: LocalWakes".to_string(),
                };
                m.line(&format!("  {method}({args}): void"));
            }
            m.line("}");
            ty
        } else {
            "LeadJoinCapabilities".to_string()
        };
        let reply = if session { ", reply?: UpdateSinks['reply']" } else { "" };
        let cap = if session { "Omit<UpdateSinks, 'reply'>" } else { &sink };
        m.line(&format!(
            "export function {name}Publication(packet: {packet}, sinks: {cap}{reply}) {{"
        ));
        for (field, kind, method) in *sinks {
            let source = format!("packet.{field}");
            let call = format!("sinks.{method}");
            let line = match kind {
                Entire => format!("{call}(packet)"),
                Flag => format!("if ({source}) {call}()"),
                Each => format!("if ({source}) for (const value of {source}) {call}(value)"),
                Batch => {
                    let more = if session || *name == "wake" { ", packet" } else { "" };
                    format!("if ({source} !== undefined) {call}({source}{more})")
                }
                Addressed if *method == "reply" => {
                    format!("if (reply) for (const [id, value] of {source}) reply(id, value)")
                }
                Addressed => format!("if ({source}) for (const [id, value] of {source}) {call}(id, value)"),
            };
            m.line(&format!("  {line}"));
        }
        m.line("}");
    }
}

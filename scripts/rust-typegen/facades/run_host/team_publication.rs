//! Typed sinks for the columns of a team packet. Every packet lists the columns
//! with content in the order in which Rust wants them delivered.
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
            ("wake", Entire, "wake"),
            ("ready", Each, "ready"),
        ],
    },
    Publication {
        name: "settlement",
        packet: "JoinSettlement",
        sinks: &[
            ("progress", Batch, "progress"),
            ("timeline", Each, "publish"),
            ("removed", Each, "forget"),
            ("members", Each, "ready"),
            ("wakeLead", Flag, "wakeLead"),
        ],
    },
    Publication {
        name: "join",
        packet: "JoinPublication",
        sinks: &[
            ("timeline", Each, "publish"),
            ("event", Batch, "publish"),
            ("mail", Entire, "mail"),
        ],
    },
];

/// The columns that Rust can name in the `order` of a packet.
pub(super) fn columns(packet: &str) -> Option<String> {
    let publication = PUBLICATIONS.iter().find(|publication| publication.packet == packet)?;
    let names = publication.sinks.iter().map(|(column, ..)| format!("'{column}'"));
    Some(names.collect::<Vec<_>>().join(" | "))
}

pub(super) fn emit(m: &mut Module) {
    m.import(
        "import type",
        &["JoinPublication", "JoinSettlement", "LocalWakes", "Update"],
        "./run-team-wire.ts",
    );
    m.import("import type", &["LeadJoinCapabilities"], "./run-lead-synthesis.ts");
    for Publication { name, packet, sinks } in PUBLICATIONS {
        let session = *name == "session";
        if session {
            m.line(&format!("export interface {packet}Sinks {{"));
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
        }
        let sink = if session {
            "Omit<UpdateSinks, 'reply'>, reply?: UpdateSinks['reply']"
        } else {
            "LeadJoinCapabilities"
        };
        m.line(&format!(
            "export function {name}Publication(packet: {packet}, sinks: {sink}) {{"
        ));
        m.line("  for (const column of packet.order) switch (column) {");
        for (field, kind, method) in *sinks {
            let source = format!("packet.{field}!");
            let call = if *method == "reply" {
                "reply!".into()
            } else {
                format!("sinks.{method}")
            };
            let line = match kind {
                Entire => format!("{call}(packet)"),
                Flag => format!("{call}()"),
                Each => format!("for (const value of {source}) {call}(value)"),
                Batch if session => format!("{call}({source}, packet)"),
                Batch => format!("{call}({source})"),
                Addressed => format!("for (const [id, value] of {source}) {call}(id, value)"),
            };
            m.line(&format!("    case '{field}': {line}; break"));
        }
        m.line("  }");
        m.line("}");
    }
}

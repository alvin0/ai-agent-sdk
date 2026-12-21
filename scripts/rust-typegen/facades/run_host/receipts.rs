//! Compile the structured reads at effect completion. Descriptor records must
//! never invoke getters. Correlation reads all fields before validation, while
//! counters and store rows stop at the first malformed field.
use super::{Module, quote};

#[derive(Clone, Copy)]
enum Access {
    Descriptor,
    Exact,
    Property,
    Snapshot,
}
#[derive(Clone, Copy)]
enum Value {
    Text,
    OptionalId,
    Parent,
    OptionalCounter,
    Nullable(&'static str),
    OptionalReason,
    Packet(&'static str),
    List(&'static str),
    OptionalFlag,
    Version,
}
struct Record {
    name: &'static str,
    access: Access,
    fields: &'static [(&'static str, Value)],
    failure: &'static str,
}
use Access::*;
use Value::*;
const BAD_STORE: &str = "Invalid memory store result";
const BAD_ITEM: &str = "Invalid memory snapshot";
const RECORDS: &[Record] = &[
    Record {
        name: "storeRow",
        access: Descriptor,
        failure: BAD_ITEM,
        fields: &[
            ("id", Text),
            ("kind", Text),
            ("content", Text),
            ("createdAt", Text),
            ("updatedAt", Text),
        ],
    },
    Record {
        name: "storeSnapshot",
        access: Descriptor,
        failure: BAD_ITEM,
        fields: &[
            ("version", Version),
            ("items", List("storeRow")),
            ("explicitOriginalObjective", OptionalFlag),
        ],
    },
    Record {
        name: "storeLoad",
        access: Exact,
        failure: BAD_STORE,
        fields: &[("revision", Text), ("snapshot", Packet("storeSnapshot"))],
    },
    Record {
        name: "storeCommit",
        access: Exact,
        failure: BAD_STORE,
        fields: &[("revision", Text)],
    },
    Record {
        name: "usageCounters",
        access: Property,
        failure: "Invalid usage counters",
        fields: &[
            ("inputTokens", OptionalCounter),
            ("outputTokens", OptionalCounter),
            ("totalTokens", OptionalCounter),
            ("cacheReadTokens", OptionalCounter),
            ("cacheWriteTokens", OptionalCounter),
            ("reasoningTokens", OptionalCounter),
        ],
    },
    Record {
        name: "spanCorrelation",
        access: Snapshot,
        failure: "observation backend returned an invalid run span",
        fields: &[
            ("traceId", Text),
            ("spanId", Text),
            ("parentSpanId", Parent),
            ("runId", Text),
            ("conversationId", OptionalId),
            ("sessionId", OptionalId),
            ("turnId", OptionalId),
            ("modelCallId", OptionalId),
            ("attemptId", OptionalId),
            ("toolCallId", OptionalId),
            ("providerRequestId", OptionalId),
        ],
    },
    Record {
        name: "deliveryReceipt",
        access: Snapshot,
        failure: "Invalid delivery receipt",
        fields: &[
            ("eventId", Nullable("string")),
            ("status", Nullable("string")),
            ("durable", Nullable("boolean")),
            ("boundary", Nullable("string")),
            ("reason", OptionalReason),
        ],
    },
    Record {
        name: "spillReceipt",
        access: Snapshot,
        failure: "Invalid spill record",
        fields: &[
            ("retrieval", Nullable("string")),
            ("locator", Nullable("string")),
            ("bytes", Nullable("number")),
        ],
    },
];

pub(super) fn emit(m: &mut Module) {
    super::replies::emit(m);
    m.import("import", &["ownData", "boundedRows"], "./run-descriptor.ts");
    for record in RECORDS {
        record.emit(m);
    }
}

impl Record {
    fn emit(&self, m: &mut Module) {
        let name = self.name;
        let fail = format!("throw new TypeError({})", quote(self.failure));
        let bounded = self.fields.iter().any(|(_, v)| matches!(v, Packet(_) | List(_)));
        let params = if bounded { ", maxItems: number" } else { "" };
        let visibility = if matches!(self.access, Descriptor) {
            ""
        } else {
            "export "
        };
        m.line(&format!("{visibility}function {name}(source: unknown{params}) {{"));
        let keys = self.fields.iter().map(|(k, _)| *k).collect::<Vec<_>>();
        if !matches!(self.access, Snapshot) {
            let array = if matches!(self.access, Property) {
                ""
            } else {
                " || Array.isArray(source)"
            };
            m.line(&format!(
                "  if (source === null || typeof source !== 'object'{array}) {fail}"
            ));
        }
        if matches!(self.access, Exact) {
            let allowed = keys.iter().map(|k| quote(k)).collect::<Vec<_>>().join(", ");
            m.line(&format!(
                "  if (Reflect.ownKeys(source).some(k => typeof k !== 'string' || ![{allowed}].includes(k))) {fail}"
            ));
        }
        if matches!(self.access, Snapshot) {
            m.line(&format!(
                "  const {{ {} }} = source as Record<string, unknown>",
                keys.join(", ")
            ));
        }
        let mut out = vec![];
        let mut delayed = vec![];
        for &(k, v) in self.fields {
            match self.access {
                Snapshot => (),
                Property => m.line(&format!("  const {k} = (source as Record<string, unknown>).{k}")),
                _ => m.line(&format!(
                    "  const {k} = ownData(source, {}{})",
                    quote(k),
                    if matches!(v, OptionalFlag) { ", true" } else { "" }
                )),
            }
            let mut field = k.to_owned();
            let test = match v {
                Text => Some(format!("typeof {k} !== 'string'")),
                Parent => {
                    field = format!("{k}: {k} ?? null");
                    Some(format!("{k} != null && typeof {k} !== 'string'"))
                }
                OptionalId => {
                    field = format!("...({k} == null ? {{}} : {{ {k} }})");
                    Some(format!("{k} != null && (typeof {k} !== 'string' || {k} === '')"))
                }
                OptionalCounter => {
                    field = format!("...({k} === undefined ? {{}} : {{ {k} }})");
                    Some(format!(
                        "{k} !== undefined && (typeof {k} !== 'number' || !Number.isFinite({k}))"
                    ))
                }
                Nullable(kind) => {
                    field = format!("{k}: typeof {k} === '{kind}' ? {k} : null");
                    None
                }
                OptionalReason => {
                    field = format!("{k}: typeof {k} === 'string' || {k} === undefined ? {k} : null");
                    None
                }
                OptionalFlag => Some(format!("{k} !== undefined && {k} !== true")),
                Version => {
                    delayed.push(format!("{k} !== 1"));
                    None
                }
                List(row) => {
                    for check in delayed.drain(..) {
                        m.line(&format!("  if ({check}) {fail}"));
                    }
                    m.line(&format!("  const projected = boundedRows({k}, maxItems, {row})"));
                    field = format!("{k}: projected");
                    None
                }
                Packet(child) => {
                    field = format!("{k}: {child}({k}, maxItems)");
                    None
                }
            };
            if let Some(test) = test {
                m.line(&format!("  if ({test}) {fail}"));
            }
            out.push(field);
        }
        assert!(delayed.is_empty());
        m.line(&format!("  return {{ {} }}", out.join(", ")));
        m.line("}");
    }
}

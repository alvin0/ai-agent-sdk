//! Stamped commands, synchronous reads and receipt publications for a team
//! port. Do not expose the engine or a dispatcher to the public team object.
use super::{Fields, Module};
enum Input {
    Plain,
    Encoded,
    Stamped,
    Now,
    Close,
}
enum Output {
    Plain,
    Publish(&'static str),
    Decode(&'static str),
}
struct Method(&'static str, Fields, Input, Output);

const MEMBER: Fields = &[("member", "number")];
const METHODS: &[Method] = &[
    Method(
        "timelineSnapshot",
        &[("stamp", "ReturnType<typeof runStamp>")],
        Input::Encoded,
        Output::Plain,
    ),
    Method(
        "controlCatalog",
        &[("member", "number"), ("publicTools?", "boolean")],
        Input::Plain,
        Output::Plain,
    ),
    Method("mailboxView", &[], Input::Plain, Output::Plain),
    Method(
        "recordMemberOutcome",
        &[("member", "string"), ("outcome", "unknown"), ("report", "unknown")],
        Input::Stamped,
        Output::Publish("void"),
    ),
    Method(
        "workerAt",
        &[("address", "string")],
        Input::Plain,
        Output::Decode(
            "{ member: number; worker: ManagedAgentWorker | null; active: boolean; lease: 'snapshot' | 'wait' } | null",
        ),
    ),
    Method("workers", &[], Input::Plain, Output::Plain),
    Method("beginCloseWorker", MEMBER, Input::Plain, Output::Plain),
    Method(
        "boardCommand",
        &[("input", "unknown")],
        Input::Encoded,
        Output::Publish("unknown"),
    ),
    Method(
        "finishMail",
        &[(
            "replies",
            "{ ticket: number; error?: string; used: boolean; value?: unknown }[]",
        )],
        Input::Stamped,
        Output::Publish("(ManagedAgentWorker | { fault: string })[]"),
    ),
    Method("cancelMember", MEMBER, Input::Now, Output::Publish("void")),
    Method(
        "closeWorker",
        &[("member", "number"), ("expired?", "boolean")],
        Input::Close,
        Output::Publish("void"),
    ),
    Method(
        "readResult",
        &[("member", "number"), ("forLead", "boolean = false")],
        Input::Plain,
        Output::Plain,
    ),
];

pub(super) fn emit(m: &mut Module) {
    m.import(
        "import type",
        &["ManagedAgentWorker"],
        "../../agent/team/managed-types.ts",
    );
    m.import("import type", &["TeamEngine"], "./run-ports.ts");
    m.import("import", &["runStamp"], "./run-engine-model.ts");
    m.line("export function teamCommands(engine: TeamEngine, publish: <T>(packet: string) => T) {");
    m.line("  return {");
    for Method(name, params, input, output) in METHODS {
        let signature = params
            .iter()
            .map(|(key, ty)| format!("{key}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = params
            .iter()
            .map(|(key, _)| key.trim_end_matches('?'))
            .collect::<Vec<_>>()
            .join(", ");
        let input = match input {
            Input::Plain => args,
            Input::Encoded => {
                assert_eq!(params.len(), 1);
                format!("JSON.stringify({args})")
            }
            Input::Close => "member, JSON.stringify({ stamp: runStamp(), expired })".to_owned(),
            Input::Now => format!("{args}, JSON.stringify(runStamp())"),
            Input::Stamped => format!("JSON.stringify({{ {args}, stamp: runStamp() }})"),
        };
        let call = format!("engine.{name}({input})");
        let body = match output {
            Output::Plain => format!("return {call}"),
            Output::Decode(ty) => format!("return JSON.parse({call}) as {ty}"),
            Output::Publish("void") => format!("publish({call})"),
            Output::Publish(ty) => format!("return publish<{ty}>({call})"),
        };
        m.line(&format!("    {name}({signature}) {{ {body} }},"));
    }
    m.line("  }");
    m.line("}");
}

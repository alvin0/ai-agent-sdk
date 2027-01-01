//! One typed adapter per coordinator operation, shared between the two
//! backends. Request fields are in wire order. No address dispatch at runtime.
use super::{Fields, Module};

enum Body {
    /// Commands of members, with values from user code.
    Replies,
    Value,
    Packet(Fields),
}
enum Reply {
    Raw,
    Read(&'static str),
    Join(&'static str, &'static str),
    Batch(&'static str),
}
use Body::*;
use Reply::*;

struct Call(&'static str, &'static str, &'static str, Fields, Body, Reply);
const STAMP: &str = "ReturnType<typeof runStamp>";
const CALLS: &[Call] = &[
    Call(
        "Team",
        "apply",
        "applyTeam",
        &[("commands", "Command[]")],
        Replies,
        Read("Update"),
    ),
    Call(
        "Team",
        "configureManaged",
        "configureManaged",
        &[("configuration", "unknown")],
        Value,
        Read(concat!(
            "{ setup: boolean; instructions: string; allowed?: string[]; toolScope?: ToolScope }",
            " | { fault: { name: string; message: string } }"
        )),
    ),
    Call(
        "Team",
        "admitWorker",
        "admitSession",
        &[("input", "unknown")],
        Value,
        Read("Admission"),
    ),
    Call(
        "Team",
        "spawnLocal",
        "admitLocal",
        &[
            ("request", "ManagedAgentSpawnRequest"),
            ("stamp", STAMP),
            ("signal?", "AbortSignal"),
            ("intercept?", "() => boolean"),
            ("running?", "boolean"),
        ],
        Packet(&[
            ("request", "request"),
            ("stamp", "stamp"),
            ("aborted", "signal?.aborted"),
            ("intercept", "intercept?.()"),
            ("running", "running"),
        ]),
        Read(concat!(
            "LocalAdmission | { fault: { code: string; message: string; name: string; ",
            "argument: boolean; abort: boolean }; timeline?: AgentTeamEvent[] | null }"
        )),
    ),
    Call(
        "Team",
        "beginWorkerSetups",
        "reserveSetups",
        &[(
            "inputs",
            "{ member: number; stamp: Stamp; source: WorkerSetupRequest['select']['key']; lead: string; worker: string | undefined }",
        )],
        Value,
        Batch("WorkerSetupRequest"),
    ),
    Call(
        "Team",
        "finishWorkerSetups",
        "completeSetups",
        &[("inputs", "SetupCompletion")],
        Value,
        Batch("WorkerSetupResult"),
    ),
    Call(
        "Team",
        "beginDispose",
        "beginDispose",
        &[("host", "{ workerLifecycle?: boolean; supplied: boolean }")],
        Packet(&[("...", "runStamp()"), ("host", "host")]),
        Read(
            "Update & { value: { reason: string | null; stopProgress: boolean; endMembers: boolean; propagate: 'transport' } }",
        ),
    ),
    Call(
        "Team",
        "finishDispose",
        "finishDispose",
        &[],
        Packet(&[("...", "runStamp()")]),
        Raw,
    ),
    Call(
        "Team",
        "stageStart",
        "stageStart",
        &[("member", "number")],
        Packet(&[("member", "member"), ("stamp", "runStamp()")]),
        Read("CallerMail[] | null"),
    ),
    Call(
        "Team",
        "sendLocalMessage",
        "sendMail",
        &[("request", "Omit<SendAgentMessageRequest, 'signal'>")],
        Packet(&[("...", "request"), ("stamp", "runStamp()")]),
        Read(
            "LinkedStart | (LocalWakes & { receipt: SendAgentMessageResult; timeline?: AgentTeamEvent[]; ready?: number[] })",
        ),
    ),
    Call(
        "Team",
        "beginHostWait",
        "beginHostWait",
        &[("sender", "string"), ("targets", "readonly string[]")],
        Packet(&[("sender", "sender"), ("targets", "targets")]),
        Read("number | null"),
    ),
    Call(
        "Join",
        "advanceLeadJoin",
        "advanceJoin",
        &[
            ("invocation", "number"),
            ("wake", "number | undefined"),
            ("running", "boolean"),
            ("stopped", "boolean"),
        ],
        Packet(&[
            ("invocation", "invocation"),
            ("wake", "wake"),
            ("running", "running"),
            ("stopped", "stopped"),
            ("stamp", "runStamp()"),
        ]),
        Join("JoinPublication", "join"),
    ),
    Call(
        "Join",
        "endLeadJoin",
        "endJoin",
        &[
            ("invocation", "number"),
            ("timeout", "boolean"),
            ("failed", "boolean"),
            ("aborted", "boolean"),
        ],
        Packet(&[
            ("kind", "{ settled: { timeout, failed, aborted } }"),
            ("invocation", "invocation"),
            ("stamp", "runStamp()"),
        ]),
        Join("JoinSettlement", "settlement"),
    ),
    Call(
        "Join",
        "endLeadJoin",
        "confirmJoin",
        &[("invocation", "number")],
        Packet(&[
            ("kind", "'closed'"),
            ("invocation", "invocation"),
            ("stamp", "runStamp()"),
        ]),
        Join("JoinSettlement", "settlement"),
    ),
    Call(
        "LinkedTeam",
        "finishPeerWake",
        "finishPeerWake",
        &[("wake", "Wake")],
        Value,
        Read("Wake | null"),
    ),
    Call(
        "LinkedTeam",
        "finishLinkedSend",
        "finishPeerSend",
        &[
            ("id", "number"),
            ("peer", "number"),
            ("receipt", "PeerReceipt"),
            ("started", "boolean"),
        ],
        Packet(&[
            ("id", "id"),
            ("peer", "peer"),
            ("...", "receipt"),
            ("started", "started"),
        ]),
        Read("PeerPublication | null"),
    ),
    Call(
        "Progress",
        "progressAction",
        "publishProgress",
        &[("command", "ProgressCommand")],
        Packet(&[("...", "command"), ("stamp", "runStamp()")]),
        Read("ProgressAction[]"),
    ),
    Call(
        "Progress",
        "progressAction",
        "configureProgress",
        &[("kind", "'parse' | 'configure'"), ("args", "unknown")],
        Packet(&[("kind", "kind"), ("arguments", "args"), ("stamp", "runStamp()")]),
        Read("ProgressReply"),
    ),
];

pub(super) fn emit(m: &mut Module) {
    m.import(
        "import type",
        &["TeamEngine", "JoinEngine", "ProgressEngine", "LinkedTeamEngine"],
        "./run-ports.ts",
    );
    m.import("import type", &["LeadJoinCapabilities"], "./run-lead-synthesis.ts");
    m.import(
        "import type",
        &["AgentTeamEvent", "SendAgentMessageRequest", "SendAgentMessageResult"],
        "../../agent/team/types.ts",
    );
    m.import(
        "import type",
        &["ManagedAgentSpawnRequest"],
        "../../agent/team/managed-types.ts",
    );
    m.import(
        "import type",
        &[
            "Command",
            "Update",
            "ToolScope",
            "Admission",
            "LocalAdmission",
            "SetupCompletion",
            "WorkerSetupRequest",
            "WorkerSetupResult",
            "CallerMail",
            "LinkedStart",
            "LocalWakes",
            "JoinPublication",
            "JoinSettlement",
            "Wake",
            "PeerReceipt",
            "PeerPublication",
            "ProgressCommand",
            "ProgressReply",
            "ProgressAction",
        ],
        "./run-team-wire.ts",
    );
    m.import(
        "import",
        &["joinPublication", "settlementPublication"],
        "./run-team-publication.ts",
    );
    m.import("import", &["encodeCommands", "type Refuse"], "./run-channels.ts");
    m.import("import", &["runStamp"], "./run-engine-model.ts");
    m.import("import", &["bindSetupReceipts"], "./run-team-setup-batch.ts");
    m.line("type Stamp = ReturnType<typeof runStamp>");
    for Call(port, method, name, params, body, reply) in CALLS {
        let mut signature = format!("engine: {port}Engine");
        if let Batch(output) = reply {
            let ty = params[0].1;
            m.line(&format!(
                "export function {name}({signature}, publish: <T>(packet: string) => T) {{"
            ));
            m.line(&format!(
                "  return bindSetupReceipts<{ty}, {output}>(inputs => publish(engine.{method}(JSON.stringify(inputs))))"
            ));
            m.line("}");
            continue;
        }
        if matches!(reply, Join(..)) {
            signature.push_str(", sinks: LeadJoinCapabilities");
        }
        for (key, ty) in *params {
            signature.push_str(&format!(", {key}: {ty}"));
        }
        let (encode, refuse) = if matches!(body, Replies) {
            signature.push_str(", refuse: Refuse");
            ("encodeCommands", ", refuse")
        } else {
            ("JSON.stringify", "")
        };
        let request = match body {
            Replies | Value => params[0].0.to_string(),
            Packet(fields) => {
                let items = fields
                    .iter()
                    .map(|(key, value)| {
                        if key == value {
                            key.to_string()
                        } else if *key == "..." {
                            format!("...{value}")
                        } else {
                            format!("{key}: {value}")
                        }
                    })
                    .collect::<Vec<_>>();
                format!("{{ {} }}", items.join(", "))
            }
        };
        m.line(&format!("export function {name}({signature}) {{"));
        let call = format!("engine.{method}({encode}({request}{refuse}))");
        match reply {
            Batch(_) => unreachable!(),
            Raw => m.line(&format!("  return {call}")),
            Read(ty) => m.line(&format!("  return JSON.parse({call}) as {ty}")),
            Join(ty, action) => {
                m.line(&format!("  const update = JSON.parse({call}) as {ty}"));
                m.line(&format!("  {action}Publication(update, sinks)"));
                m.line("  return update");
            }
        }
        m.line("}");
    }
}

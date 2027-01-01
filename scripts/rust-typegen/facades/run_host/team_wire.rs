//! Closed team messages. All channels use the same discriminated-union
//! compiler, including the success, stale and cancellation receipts.
use super::{Fields, Module, quote};

const ERROR: Fields = &[("message", "string")];
const TICKET: Fields = &[("ticket", "number")];
const EVENT: &str = "TeamProgressEvent";
const RECEIPT: &str = "SendAgentMessageResult";
const STAMP: &str = "ReturnType<typeof runStamp>";
const WORKER: &str = "ManagedAgentWorker";
const CASES: &[(&str, &[(&str, Fields)])] = &[
    (
        "ProgressCommand",
        &[
            ("timer", TICKET),
            ("observed", &[("ticket", "number | undefined"), ("threw", "boolean[]")]),
            (
                "stop",
                &[("reason", "TeamProgressHostStopReason | 'closed' | 'steered'")],
            ),
        ],
    ),
    (
        "ProgressAction",
        &[
            (
                "arm",
                &[("schedule", "number"), ("ticket", "number"), ("delayMs", "number")],
            ),
            ("disarm", &[("schedule", "number"), ("event?", EVENT)]),
            ("deliver", &[("ticket", "number"), ("event", EVENT)]),
        ],
    ),
    (
        "WorkerSetupResult",
        &[
            (
                "ready",
                &[
                    ("agentId", "string"),
                    ("useLeadTools", "boolean"),
                    ("skillSelection?", "{ lead: number[]; worker: number[] }"),
                    ("worker", WORKER),
                    ("toolScope?", "ToolScope"),
                    ("mail?", "CallerMail"),
                    (
                        "driver",
                        "{ structured?: true; nativeTools?: true; scope: 'setup' | 'transport'; delivery: 'direct' | 'observed'; discover: boolean; domain: boolean; native: boolean; interactive: boolean; publish: boolean; observe: boolean; instructions: boolean }",
                    ),
                    (
                        "settlement",
                        "{ action: { op: 'callUser'; key: 'ready'; args: [] }; release: false }",
                    ),
                ],
            ),
            ("failed", &[("message", "string"), ("expired?", "true")]),
            ("cancelled", &[]),
            ("stale", &[]),
        ],
    ),
    (
        "WorkerSetupReceipt",
        &[
            ("template", &[("agentId", "string"), ("inheritance", "WorkerGuards")]),
            (
                "configured",
                &[
                    ("config", "ReturnType<typeof captureWorkerSession>['configuration']"),
                    ("agentId", "string"),
                    ("conversationId?", "string"),
                    ("inheritance?", "WorkerGuards"),
                ],
            ),
            ("failed", ERROR),
            ("cancelled", &[]),
        ],
    ),
    (
        "PeerDelivery",
        &[
            ("linked", &[("input", "Omit<LinkedAgentSendInput, 'signal'>")]),
            ("attached", &[("message", "UserMessage")]),
        ],
    ),
    (
        "PeerReceipt",
        &[
            ("returned", &[("result", "LinkedAgentResult")]),
            ("acknowledged", &[]),
            ("threw", &[("error", "string")]),
            ("injected", &[]),
            ("cancelled", &[]),
        ],
    ),
    (
        "TeamReceipt",
        &[
            (
                "waitTimer",
                &[("input", "{ effect: number; stamp: Stamp; interrupted?: true }")],
            ),
            ("closeReceipt", &[("input", "{ cancellation: number; stamp: Stamp }")]),
            ("redirectReceipt", &[("input", "{ receipt: Redirect; stamp: Stamp }")]),
        ],
    ),
];

const RECORDS: &[(&str, Fields)] = &[
    (
        "JoinStep",
        &[
            (
                "action",
                "import('./host-executor.ts').WireAction<'take' | 'idle' | 'wait' | 'wake' | 'error', unknown[]>",
            ),
            ("signal?", "boolean"),
            ("save?", "boolean"),
            ("ticket?", "number"),
            ("timeoutMs?", "number"),
            ("message?", "string"),
            ("caller?", "true"),
            ("rejected?", "import('./host-executor.ts').WireAction"),
            ("deadline?", "import('./host-executor.ts').WireAction"),
        ],
    ),
    (
        "JoinPublication",
        &[
            ("step", "JoinStep"),
            ("event?", "TeamTimelineEvent"),
            ("timeline?", "TeamTimelineEvent[]"),
            ("mail?", "CallerMail[]"),
        ],
    ),
    (
        "JoinSettlement",
        &[
            ("cancel?", "true"),
            ("members", "number[]"),
            ("removed?", "number[]"),
            ("progress?", "ProgressAction[]"),
            ("timeline?", "TeamTimelineEvent[]"),
            ("wakeLead?", "true"),
        ],
    ),
    (
        "ProgressReply",
        &[
            ("error", "{ name: string; message: string } | null"),
            ("actions", "ProgressAction[] | null"),
            ("value", "JsonValue"),
        ],
    ),
    (
        "ToolScope",
        &[("slots", "readonly number[]"), ("restrictDomain", "boolean")],
    ),
    (
        "SetupCompletion",
        &[
            ("member", "number"),
            ("id", "number"),
            ("stamp", STAMP),
            ("outcome", "WorkerSetupReceipt"),
            ("drive?", "object | undefined"),
        ],
    ),
    (
        "WorkerSetupRequest",
        &[
            ("id", "number"),
            ("request", "ResolvedManagedAgentSpawnRequest"),
            ("timeoutMs?", "number"),
            ("definition?", "{ id: string; name: string; instructions: string }"),
            (
                "select",
                "{ op: 'callUser'; key: 'template' | 'factory' | 'worker' | 'lead'; args: [] }",
            ),
        ],
    ),
    (
        "WorkerGuards",
        &[
            ("interceptors", "boolean"),
            ("approvals", "boolean"),
            ("unsharedHooks", "string[]"),
        ],
    ),
    ("Wake", &[("id", "number"), ("peer", "number")]),
    (
        "LinkedStart",
        &[
            ("kind", "'linked'"),
            ("sendId", "number"),
            ("peer", "number"),
            ("ready", "PeerEffect | null"),
            ("timeoutMs", "number | null"),
        ],
    ),
    (
        "PeerPublication",
        &[
            (
                "completion",
                "'accept' | 'rejectResult' | 'rejectCause' | 'acknowledge'",
            ),
            ("event", "'member-run-end' | 'member-run-error' | null"),
            ("accepted", "AgentMessageRecord | null"),
            ("ready", "PeerEffect | null"),
            ("error", "string | null"),
            ("wake", "Wake | null"),
        ],
    ),
    (
        "Redirect",
        &[("ticket", "number"), ("member", "number"), ("retiring", "number")],
    ),
    (
        "TeamActivation",
        &[
            ("member", "number"),
            ("generation", "number"),
            ("wake", "boolean"),
            ("remainingMs?", "number"),
        ],
    ),
    (
        "CallerMail",
        &[
            ("ticket", "number"),
            ("from", "string"),
            ("target", "string"),
            ("message", "string"),
            ("receipt?", RECEIPT),
            ("delivery?", "'quiet' | 'wakeup'"),
            ("timeoutMs?", "number"),
        ],
    ),
    (
        "LocalWakes",
        &[
            ("mail?", "CallerMail[]"),
            ("activations?", "TeamActivation[]"),
            ("wakeTimers?", "{ clock: number; afterMs: number | null }[]"),
            ("wakeLead?", "true"),
            ("wakeAfterMail?", "true"),
            ("redirects?", "Redirect[]"),
            ("removed?", "number[]"),
            ("prepareSetups?", "number[]"),
            ("cancelSetups?", "number[]"),
        ],
    ),
    (
        "MemberFailure",
        &[("code", "'invalid_input' | 'invalid_state'"), ("message", "string")],
    ),
    (
        "HostAdmission",
        &[
            ("name", "string"),
            ("member", "number"),
            ("instructions", "string"),
            ("agentId", "string"),
            ("conversationId", "string"),
            ("toolScope?", "ToolScope"),
            ("timeoutMs?", "number"),
        ],
    ),
    (
        "Admission",
        &[("member", "number"), ("ready", "number[]"), ("instructions", "string")],
    ),
    (
        "LocalAdmission",
        &[
            (
                "launch",
                "{ hold?: { op: 'callUser'; key: 'close'; args: [boolean] }; setup: boolean }",
            ),
            ("worker", WORKER),
            ("removed?", "number[]"),
            ("toolScope?", "ToolScope | undefined"),
            ("timeoutMs?", "number"),
            ("timeline?", "AgentTeamEvent[]"),
        ],
    ),
    (
        "Update",
        &[
            ("admissions?", "HostAdmission[]"),
            ("progress?", "ProgressAction[]"),
            ("timeline?", "AgentTeamEvent[]"),
            ("members", "[number, Receipt][]"),
            ("woken?", "[number, MemberPublication | MemberFailure][]"),
            ("ready", "number[]"),
        ],
    ),
];

const IMPORTS: &[(&str, &[&str])] = &[
    ("../../agent/team/team-timeline.ts", &["TeamTimelineEvent"]),
    (
        "../../agent/team/types.ts",
        &[
            "AgentMessageRecord",
            "AgentTeamEvent",
            "LinkedAgentSendInput",
            "LinkedAgentResult",
            "SendAgentMessageResult",
        ],
    ),
    (
        "../../agent/team/team-progress.ts",
        &["TeamProgressHostStopReason", "TeamProgressEvent"],
    ),
    (
        "../../agent/team/managed-types.ts",
        &["ManagedAgentWorker", "ResolvedManagedAgentSpawnRequest"],
    ),
    ("../../primitives/index.ts", &["JsonValue"]),
    ("../../message/index.ts", &["UserMessage"]),
    ("./run-engine-session.ts", &["captureWorkerSession"]),
    ("./run-engine-model.ts", &["runStamp"]),
    ("./run-host-executor.ts", &["MemberPublication", "SessionCommand"]),
];

pub(super) fn emit(m: &mut Module) {
    for (path, names) in IMPORTS {
        m.import("import type", names, path);
    }
    m.line("type Stamp = ReturnType<typeof runStamp>");
    for (name, variants) in CASES {
        m.line(&format!("export type {name} ="));
        for (kind, fields) in *variants {
            let mut line = format!("  | {{ kind: {}", quote(kind));
            for (key, ty) in *fields {
                line.push_str(&format!("; {key}: {ty}"));
            }
            m.line(&format!("{line} }}"));
        }
    }
    for (name, fields) in RECORDS {
        let base = match *name {
            "LocalAdmission" => " extends Admission",
            "Update" => " extends LocalWakes",
            _ => "",
        };
        m.line(&format!("export interface {name}{base} {{"));
        if let Some(columns) = super::team_publication::columns(name) {
            m.line(&format!("  order: ({columns})[]"));
        }
        for (key, ty) in *fields {
            m.line(&format!("  {key}: {ty}"));
        }
        m.line("}");
    }
    m.line("export type PeerEffect = Wake & PeerDelivery");
    m.line("export type Receipt = MemberPublication | MemberFailure | { idle: true; remaining: number | null }");
    m.line("export type Command = (SessionCommand | TeamReceipt) & { member: number; generation?: number }");
}

//! Narrow views of the native and WASM engines. The allowlists expose only
//! the methods used by each consumer. Parameter types come from the Rust
//! exports and generation fails on an inconsistent or unknown signature.
use super::Module;
const VIEWS: &[(&str, &str, &str, &[&str])] = &[
    (
        "CompactionPort",
        "AgentSessionEngine",
        "",
        &["selectCompaction", "commitCompaction", "canCompact"],
    ),
    (
        "SessionHistoryPort",
        "AgentSessionEngine",
        "",
        &["snapshot", "historyView", "historyAppend", "historyGeneration"],
    ),
    (
        "SessionMemoryPort",
        "AgentSessionEngine",
        "",
        &[
            "memorySnapshot",
            "memoryRemember",
            "memoryForget",
            "memoryRender",
            "memoryCapture",
            "memoryRewrite",
        ],
    ),
    (
        "EngineSession",
        "AgentSessionEngine",
        "SessionData, ProgramBinding",
        &[
            "attachHistory?",
            "attachMemory?",
            "start",
            "startAttached",
            "startStream",
            "resumeTurn",
            "resumeBody",
            "resumeText",
            "readRecord",
            "captureBus",
            "captureLocal",
        ],
    ),
    (
        "SessionData",
        "AgentSessionEngine",
        "SessionMemoryPort, SessionHistoryPort, CompactionPort",
        &[
            "skillLifecycle?",
            "endLifecycle?",
            "finishLifecycle?",
            "snapshot",
            "checkpoint",
            "closedCheckpoint",
            "inject",
            "hasUnansweredInput",
            "free?",
        ],
    ),
    ("ControlTicket", "ControlTicket", "", &["arguments", "start", "free?"]),
    ("RunEventsHandle", "RunEventsHandle", "", &["take", "close", "free?"]),
    (
        "JoinEngine",
        "TeamSessionEngine",
        "",
        &["beginLeadJoin", "advanceLeadJoin", "endLeadJoin"],
    ),
    (
        "LinkedTeamEngine",
        "TeamSessionEngine",
        "",
        &[
            "linkPeer",
            "attachPeer",
            "unlinkPeer",
            "finishLinkedSend",
            "finishPeerWake",
            "peerInstructions",
        ],
    ),
    (
        "ProgramBinding",
        "AgentSessionEngine",
        "",
        &[
            "openExclusiveProgram?",
            "startProgramChild",
            "resumeProgramChild",
            "observeProgramChild",
            "loadProgramResult",
            "releaseProgramResult",
        ],
    ),
    (
        "ProgressEngine",
        "TeamSessionEngine",
        "",
        &["progressObserver", "progressAction", "progressView"],
    ),
    (
        "TeamEngine",
        "TeamSessionEngine",
        "JoinEngine, ProgressEngine, LinkedTeamEngine",
        &[
            "hasMember",
            "beginWorkerSetups",
            "finishWorkerSetups",
            "beginHostWait",
            "finishHostWait",
            "controlCatalog",
            "prepareControl",
            "startControl",
            "resumeControl",
            "configureManaged",
            "spawnLocal",
            "stageStart",
            "teamMemory",
            "boardCommand",
            "finishMail",
            "cancelMember",
            "workerAt",
            "timelineSnapshot",
            "mailboxView",
            "sendLocalMessage",
            "admitWorker",
            "workers",
            "membersView",
            "recordMemberOutcome",
            "clear",
            "beginCloseWorker",
            "beginDispose",
            "finishDispose",
            "closeWorker",
            "readResult",
            "member",
            "admit",
            "apply",
            "snapshot",
            "checkpoint",
            "bindStream",
            "acquireDrive",
            "acquireStreamDrive",
            "releaseDrive",
            "driveBusy",
            "hasUnansweredInput",
            "inject",
            "remove",
            "free?",
        ],
    ),
    (
        "TurnEngine",
        "AgentSessionEngine",
        "ProgramBinding",
        &[
            "endLifecycle?",
            "finishLifecycle?",
            "attachHistory",
            "inject",
            "hasUnansweredInput",
            "checkpoint",
            "startTurn",
            "resumeTurn",
            "free?",
        ],
    ),
];

fn js_type(source: &str) -> &'static str {
    match source.trim().trim_start_matches('&').trim_start_matches("mut ") {
        "String" | "str" => "string",
        "Option<String>" => "string | null | undefined",
        "u32" | "f64" => "number",
        "bool" => "boolean",
        "ModelBody" | "LeafObservationQueue" | "CompositionQueue" => "object",
        "Unknown<'_>" | "Vec<u8>" => "Uint8Array",
        "Vec<f64>" | "[f64]" => "number[]",
        "()" => "void",
        "TeamMemberSession" => "SessionData",
        "ControlTicket" => "ControlTicket",
        "RunEventsHandle" => "RunEventsHandle",
        "RunHistoryHandle" => "SessionHistoryPort",
        "RunMemoryHandle" => "SessionMemoryPort",
        other => panic!("unsupported engine ABI type: {other}"),
    }
}

fn declarations(backend: &str) -> String {
    let root = format!("rust/{backend}/src/run_engine");
    let mut source = std::fs::read_to_string(format!("{root}.rs")).unwrap();
    for file in std::fs::read_dir(&root).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|x| x == "rs") {
            source.push_str(&std::fs::read_to_string(path).unwrap());
        }
    }
    source
}

fn signature(source: &str, engine: &str, name: &str) -> String {
    let mut method = String::new();
    for c in name.trim_end_matches('?').chars() {
        if c.is_ascii_uppercase() {
            method.push('_');
        }
        method.push(c.to_ascii_lowercase());
    }
    let prefix = format!("pub fn {method}(");
    let marker = format!("impl {engine} {{");
    let mut matches = source.split(&marker).skip(1).filter_map(|body| {
        body.split_once("\n}")
            .unwrap()
            .0
            .split_once(&prefix)
            .map(|(_, rest)| rest)
    });
    let signature = matches.next().unwrap_or_else(|| panic!("missing {engine}.{method}"));
    assert!(matches.next().is_none(), "ambiguous {engine}.{method}");
    let (args, output) = signature.split_once(" {").unwrap().0.split_once(") -> ").unwrap();
    let output = output.strip_prefix("Result<").map_or(output, |inner| {
        inner.strip_suffix('>').unwrap().trim_end_matches(", JsError")
    });
    let params = args
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.ends_with("self"))
        .map(|param| {
            let (key, ty) = param.split_once(": ").unwrap_or_else(|| panic!("{name} {param}"));
            let key = if key == "public" { "publicTools" } else { key };
            let (optional, ty) = match ty.strip_prefix("Option<") {
                Some(inner) => ("?", inner.strip_suffix('>').unwrap()),
                None => ("", ty),
            };
            format!("{key}{optional}: {}", js_type(ty))
        })
        .collect::<Vec<_>>();
    format!("{name}({}): {}", params.join(", "), js_type(output))
}

pub(super) fn emit(m: &mut Module) {
    let native = declarations("native");
    let wasm = declarations("wasm");
    for (view, engine, base, methods) in VIEWS {
        let inherit = if base.is_empty() {
            String::new()
        } else {
            format!(" extends {base}")
        };
        m.line(&format!("export interface {view}{inherit} {{"));
        if *view == "RunEventsHandle" {
            m.line("  attached?: { maxEvents: number; maxBytes: number; drained: boolean }");
        }
        for &name in *methods {
            if name == "free?" {
                m.line("  free?(): void");
                continue;
            }
            let signature_native = signature(&native, engine, name);
            let signature_wasm = signature(&wasm, engine, name);
            assert_eq!(
                signature_native, signature_wasm,
                "binding divergence for {engine}.{name}"
            );
            m.line(&format!("  {signature_native}"));
        }
        m.line("}");
    }
}

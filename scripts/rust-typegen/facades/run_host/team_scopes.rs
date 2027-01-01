//! Generate one specialized host resource per cancellation contract. A
//! subscription always has a matching release, in registration order.
//! Team deadlines can be cleared on settlement without retaining the process.
use super::Module;
#[derive(Clone, Copy)]
enum Timer {
    None,
    Deadline,
    Wait,
    Worker,
    WorkerCall,
    Peer,
}
struct Scope {
    name: &'static str,
    parent: bool,
    signals: &'static [(&'static str, bool)],
    timer: Timer,
}
use Timer::*;

const SCOPES: &[Scope] = &[
    Scope {
        name: "workerSetup",
        parent: true,
        signals: &[],
        timer: Deadline,
    },
    Scope {
        name: "workerCall",
        parent: true,
        signals: &[],
        timer: WorkerCall,
    },
    Scope {
        name: "memberCall",
        parent: false,
        signals: &[],
        timer: Worker,
    },
    Scope {
        name: "workerAdmission",
        parent: true,
        signals: &[("caller", true)],
        timer: None,
    },
    Scope {
        name: "control",
        parent: true,
        signals: &[("closed", false)],
        timer: None,
    },
    Scope {
        name: "steering",
        parent: true,
        signals: &[("interrupt", false)],
        timer: None,
    },
    Scope {
        name: "controlWait",
        parent: true,
        signals: &[],
        timer: Wait,
    },
    Scope {
        name: "peer",
        parent: false,
        signals: &[("peer", false), ("caller", true)],
        timer: Peer,
    },
];

const WORKER_ERROR: &str = "workerDeadline()";

pub(super) fn emit(m: &mut Module) {
    m.import("import", &["runAbortScope", "unrefDeadline"], "./run-abort-scope.ts");
    m.import("import", &["queueBindings"], "./run-team-setup-batch.ts");
    m.line("export function workerDeadline() {");
    m.line("  const { message, name, code } = queueBindings().deadline");
    m.line("  return Object.assign(new Error(message), { name, code })");
    m.line("}");
    m.line("function releaseEmptyScope() {}");
    for Scope {
        name,
        parent,
        signals,
        timer,
    } in SCOPES
    {
        let mut params = Vec::new();
        let mut dispose = Vec::new();
        if *parent {
            params.push("parent: AbortSignal".into());
        }
        if matches!(timer, Worker) {
            params.push("local: AbortController".into());
        }
        for (source, optional) in *signals {
            let extra = if *optional { " | undefined" } else { "" };
            params.push(format!("{source}: AbortSignal{extra}"));
        }
        match timer {
            None => (),
            Peer => params.push("ms: number | null".into()),
            Wait => params.push("ms: number".into()),
            _ => params.push("ms: number | undefined".into()),
        }
        let deadline = match timer {
            Deadline => "deadline: AbortSignal | undefined; ",
            Wait => "deadline: AbortSignal; ",
            _ => "",
        };
        m.line(&format!(
            "export function {name}Scope({}): {{ signal: AbortSignal; {deadline}dispose(): void }} {{",
            params.join(", ")
        ));
        // A parent-only subscription has nothing to race or release. Keep
        // the original signal and its reason, including a pre-existing abort.
        if signals.iter().all(|(_, optional)| *optional) && !matches!(timer, Wait | Peer) {
            let mut absent: Vec<_> = signals
                .iter()
                .map(|(name, _)| format!("{name} === undefined"))
                .collect();
            if !matches!(timer, None) {
                absent.push("ms === undefined".to_owned());
            }
            let signal = if *parent { "parent" } else { "local.signal" };
            let extra = if matches!(timer, Deadline) {
                "deadline: undefined, "
            } else {
                ""
            };
            m.line(&format!(
                "  if ({}) return {{ signal: {signal}, {extra}dispose: releaseEmptyScope }}",
                absent.join(" && ")
            ));
        }
        if matches!(timer, Wait) {
            m.line("  const deadline = AbortSignal.timeout(ms)");
        }
        if !matches!(timer, Worker) {
            m.line("  const local = new AbortController()");
        }
        if *parent {
            m.line("  const scope = runAbortScope(local, parent)");
        }
        for (source, optional) in *signals {
            let access = if *optional { "?." } else { "." };
            let cancel = format!("cancel_{source}");
            m.line(&format!("  const {cancel} = () => local.abort({source}{access}reason)"));
            m.line(&format!("  if ({source}{access}aborted) {cancel}()"));
            m.line(&format!(
                "  else {source}{access}addEventListener('abort', {cancel}, {{ once: true }})"
            ));
            dispose.push(format!("{source}{access}removeEventListener('abort', {cancel})"));
        }
        match timer {
            Deadline | Wait | Worker => {
                let access = if matches!(timer, Wait) {
                    "."
                } else {
                    m.line("  const deadline = ms === undefined ? undefined : AbortSignal.timeout(ms)");
                    "?."
                };
                let cause = if matches!(timer, Worker) {
                    WORKER_ERROR.to_string()
                } else {
                    format!("deadline{access}reason")
                };
                m.line(&format!("  const expire = () => local.abort({cause})"));
                m.line(&format!("  if (deadline{access}aborted) expire()"));
                m.line(&format!(
                    "  else deadline{access}addEventListener('abort', expire, {{ once: true }})"
                ));
                dispose.push(format!("deadline{access}removeEventListener('abort', expire)"));
            }
            Peer | WorkerCall => {
                let (missing, cause) = if matches!(timer, Peer) {
                    (
                        "null",
                        "new DOMException(queueBindings().deadline.message, queueBindings().deadline.name)",
                    )
                } else {
                    ("undefined", WORKER_ERROR)
                };
                m.line(&format!(
                    "  const timer = ms === {missing} ? undefined : setTimeout(() => local.abort({cause}), ms)"
                ));
                m.line("  unrefDeadline(timer)");
                dispose.push("clearTimeout(timer)".into());
            }
            None => (),
        }
        if *parent {
            dispose.push("scope.dispose()".into());
        }
        let signal = if *parent { "scope.signal" } else { "local.signal" };
        let deadline = if matches!(timer, Deadline | Wait) {
            "deadline, "
        } else {
            ""
        };
        m.line(&format!("  return {{ signal: {signal}, {deadline}dispose() {{"));
        for release in dispose {
            m.line(&format!("    {release}"));
        }
        m.line("  } }");
        m.line("}");
    }
}

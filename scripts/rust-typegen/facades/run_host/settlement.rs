//! Public failure taxonomy for host deadlines. Each entry specifies a resource,
//! clock and exception family. A host supplies the elapsed time and cause.
use super::{Module, quote};

#[derive(Clone, Copy)]
enum Resource {
    Pipeline,
    Execution,
    Body,
    Stream,
    Hook,
}

#[derive(Clone, Copy)]
enum Clock {
    Execution,
    Teardown,
}

const DEADLINES: &[(&str, Resource, Clock)] = &[
    ("pipelineTeardown", Resource::Pipeline, Clock::Teardown),
    ("executionTeardown", Resource::Execution, Clock::Teardown),
    ("bodyTeardown", Resource::Body, Clock::Teardown),
    ("streamTeardown", Resource::Stream, Clock::Teardown),
    ("hookTeardown", Resource::Hook, Clock::Teardown),
    ("hookExpired", Resource::Hook, Clock::Execution),
];

pub(super) fn emit(m: &mut Module) {
    use Resource::*;
    m.import("import", &["ModelError"], "../../errors/model-error.ts");
    m.import("import", &["ToolError"], "../../agent/tool/errors.ts");
    m.import("import", &["AgentSdkError"], "../../errors/agent-sdk-error.ts");
    for (name, value) in [
        ("defaultTeardownMs", 30_000),
        ("defaultRunObserverMs", 30_000),
        ("defaultTeamObserverMs", 1_000),
        ("defaultStreamEvents", 100_000),
        ("defaultStreamBytes", 16_777_216),
    ] {
        m.line(&format!("export const {name} = {value}"));
    }
    for (subject, action, code) in [
        ("member", "cancel", "TEAM_CANCELLATION_TIMEOUT"),
        ("team", "dispose", "TEAM_DISPOSE_TIMEOUT"),
    ] {
        m.line(&format!("export const {subject}Deadline = (name: string, ms: number) =>"));
        m.line(&format!("  new AgentSdkError(`A2A {subject} '${{name}}' did not {action} within ${{ms}}ms`, {})", quote(code)));
    }
    for &(method, resource, clock) in DEADLINES {
        let subject = match resource {
            Pipeline => "tool pipeline",
            Execution => "tool \"${name}\" execution",
            Body => "tool",
            Stream => "model stream",
            Hook => "turn hook '${name}'",
        };
        let action = match (clock, resource) {
            (Clock::Execution, _) => "exceeded",
            (Clock::Teardown, Body) => "ignored timeout cancellation for more than",
            (Clock::Teardown, _) => "ignored cancellation for more than",
        };
        let warning = match resource {
            Pipeline | Execution | Body => "; the in-process operation may still be running",
            Stream => "; the adapter operation may still be running",
            Hook => "",
        };
        let message = format!("`{subject} {action} ${{ms}}ms{warning}`");
        let mut args = vec![match clock {
            Clock::Execution => "ms: number | undefined",
            Clock::Teardown => "ms: number",
        }];
        if matches!(resource, Execution | Hook) {
            args.push("name: string");
        }
        if !matches!(resource, Stream) {
            args.push("cause: unknown");
        }
        let error = match resource {
            Pipeline | Execution | Body => format!("ToolError.fatal({message}, 'TOOL_TEARDOWN_TIMEOUT', {{ cause }})"),
            Stream => format!("new ModelError({message}, 'MODEL_TEARDOWN_TIMEOUT')"),
            Hook => {
                let code = quote(match clock {
                    Clock::Execution => "HOOK_TIMEOUT",
                    Clock::Teardown => "HOOK_TEARDOWN_TIMEOUT",
                });
                format!("Object.assign(new Error({message}, {{ cause }}), {{ code: {code} }})")
            }
        };
        m.line(&format!("export const {method} = ({}) => {error}", args.join(", ")));
    }
}

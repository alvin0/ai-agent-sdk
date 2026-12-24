//! Context section definitions and the per-turn section runtime: constants come from the Rust
//! constant file and every function forwards to the Rust `contextSections` glue.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, declared_class, surfaces};
use super::codex_surface::verbatim;

#[path = "../../../rust/core/src/agent_definition/context_constants.rs"]
mod constants;

fn sections(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("contextSections")
        .layout(&[Slot::Action, Slot::Params, Slot::Raw("AgentSdkError")], None)
}

const OPTIONS: &str = "export interface ContextSectionRuntimeOptions {
  readonly sections: readonly ContextSection[]
  readonly history: History
  readonly logger?: SdkLogger
  /** Bounds one resolve the same way a turn hook is bounded. */
  readonly guard?: <T>(pending: Promise<T>, name: string) => Promise<T>
  readonly maxTextBytes?: number
  /** Conversation identity handed to every resolve. */
  readonly scope?: ContextSectionScope
}";

pub(super) fn section(module: &mut Module) {
    link(module, false, &[Type("SdkLogger")], "../../logging/types.ts");
    link(module, false, &[Type("History")], "../history/history.ts");
    let types = [
        Type("ContextSection"),
        Type("ContextSectionScope"),
        Type("ContextToolTouch"),
    ];
    link(module, false, &types, "./types.ts");
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(module, false, &[Value("createUserMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("agentDefinitionTask")],
        "../../internal/rust-host/agent-definition-task.ts",
    );
    module.line(&format!(
        "export const CONTEXT_SECTION_ID_PATTERN = /{}/",
        constants::CONTEXT_SECTION_ID_PATTERN
    ));
    module.line(&format!(
        "export const CONTEXT_SECTION_INVALID = '{}'",
        constants::CONTEXT_SECTION_INVALID
    ));
    module.line(&format!(
        "export const MAX_CONTEXT_SECTION_TEXT_BYTES = {}",
        constants::MAX_CONTEXT_SECTION_TEXT_BYTES
    ));
    module.line(&format!(
        "export const CONTEXT_SECTION_PRODUCER_PREFIX = '{}'",
        constants::CONTEXT_SECTION_PRODUCER_PREFIX
    ));
    let list = "readonly ContextSection[] | undefined";
    surfaces(
        module,
        vec![
            sections(
                "defineContextSection",
                &[("input", "ContextSection")],
                "ContextSection",
                "section",
            ),
            sections("captureContextSections", &[("sections", list)], list, "sections"),
        ],
    );
    verbatim(module, OPTIONS);
    let member = |name, params, result, action| {
        Surface::new(name, params, result, action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("contextSections")
            .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params], None)
            .method()
    };
    let reconcile = &[
        ("step", "number"),
        ("touches", "readonly ContextToolTouch[]"),
        ("signal", "AbortSignal"),
    ];
    let fields = [
        "private readonly reconcileSections: (step: number, touches: readonly ContextToolTouch[], signal: AbortSignal) => Promise<void>",
    ];
    let hooks = Slot::Raw("{ agentDefinitionTask, createUserMessage }");
    declared_class(
        module,
        "ContextSectionRuntime",
        &fields,
        vec![
            Surface::new(
                "constructor",
                &[("options", "ContextSectionRuntimeOptions")],
                "void",
                "runtime",
            )
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("contextSections")
            .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params, hooks], None)
            .method()
            .constructor(),
            member("reconcile", reconcile, "Promise<void>", "reconcile"),
        ],
    );
}

use crate::hooks::{emit_hooks, event_defaults};
use crate::render::{Declaration, Item};

use super::super::{Docs, Module, Type, constants_shape, export_frozen_strings, named};
use constants_shape::Value;

struct HookEventName;

impl Declaration for HookEventName {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "HookEventName",
            docs: &[],
            generic: vec![],
            ty: Type::Indexed(Box::new(Type::Query("HOOK_EVENT_NAMES")), Box::new(named("number"))),
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    module.module_docs(HOOK_DOCS);
    ts_link!(module, type_only [[ContentBlock]] from "../../message/content.ts");
    ts_link!(module, type_only [[UserMessage]] from "../../message/message.ts");
    ts_link!(module, type_only [[ToolCallId]] from "../../primitives/brand.ts");
    ts_link!(module, type_only [[ToolExecutionResult]] from "../tool/definition.ts");
    ts_link!(module, type_only [[CompactionTrigger], [TurnEndReason]] from "../loop/event-types.ts");

    module.module_docs(&["Every event a {@link HooksConfig} can register for."]);
    let events = event_defaults::EVENT_NAMES.iter().copied().map(Value::Text).collect();
    constants_shape::emit(
        module,
        true,
        "HOOK_EVENT_NAMES",
        None,
        Value::Array(events).narrow().freeze(),
    );
    module.item::<HookEventName>();
    emit_hooks(module);
    super::shapes::optional_mapped_array(module, "HooksConfig", "E", "HookEventName", "HookRegistration");

    module.module_docs(&["The input field each event's matcher is tested against."]);
    let match_fields = event_defaults::MATCH_FIELDS
        .iter()
        .map(|&(field, value)| (field, value, ""))
        .collect::<Vec<_>>();
    export_frozen_strings(module, "HOOK_MATCH_FIELD", &match_fields);
    super::shapes::export_number(module, "DEFAULT_HOOK_TIMEOUT_MS", event_defaults::DEFAULT_TIMEOUT_MS);
    module.module_docs(&["Upper bound on consecutive Stop/SubagentStop continuations in one run."]);
    super::shapes::export_number(
        module,
        "DEFAULT_STOP_HOOK_CONTINUATION_LIMIT",
        event_defaults::DEFAULT_STOP_CONTINUATION_LIMIT,
    );
    module.module_docs(&["Identity helper with full typing for a hooks object."]);
    super::shapes::const_identity(module, "defineHooks", "T", "HooksConfig", "config");
}

const HOOK_DOCS: Docs = &[
    "Lifecycle hooks: a registry of named events, each with matcher-filtered handlers.",
    "",
    "Modelled on Claude Code's hooks (https://code.claude.com/docs/en/hooks), adapted",
    "to an in-process TypeScript SDK:",
    "",
    "- Handlers are functions. Out-of-process handlers (shell commands, HTTP",
    "  endpoints, settings files) live in `@alvin0/ai-agent-sdk-hooks-node` and adapt",
    "  to {@link HookHandler}.",
    "- All handlers matching one event run concurrently. Their outputs are merged",
    "  with the most restrictive decision winning (`deny` > `ask` > `allow`,",
    "  `block` over nothing). No ordering between handlers is promised; code that",
    "  needs ordering uses `ToolInterceptor`, which stays a nested middleware chain.",
    "- The registry compiles down to the existing extension points",
    "  (`ToolInterceptor`, `TurnHooks`, `ApprovalBroker`) instead of running beside them.",
    "",
    "Events with no SDK counterpart are intentionally absent: Setup, CwdChanged,",
    "FileChanged, ConfigChange, DirectoryAdded, WorktreeCreate/Remove, MessageDisplay,",
    "TeammateIdle, Elicitation/ElicitationResult, UserPromptExpansion,",
    "PreSkillShellCommand. They describe the Claude Code CLI, not an agent runtime.",
    "",
    "@module ai-agent-sdk/agent/hooks",
];

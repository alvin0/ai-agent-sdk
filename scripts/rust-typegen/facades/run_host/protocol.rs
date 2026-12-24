//! Host protocol rows. Delivery determines whether a synchronous receipt is
//! possible. Each row names its primary receipt. Deadline and exception
//! receipts can interrupt more than one operation.
use super::Delivery::*;
use super::Module;
use super::Operation;

pub(super) const OPERATIONS: &[Operation] = &[
    Operation {
        name: "lifecycleAdmission",
        inputs: &[
            ("request", "LifecycleAdmission"),
            ("runId", "string"),
            ("conversationId", "string"),
            ("turn?", "number"),
            ("step?", "number"),
        ],
        receipt: "lifecycleAdmission",
        delivery: Immediate,
    },
    Operation {
        name: "prepareToolSources",
        inputs: &[],
        receipt: "toolSourcesPrepared",
        delivery: Immediate,
    },
    Operation {
        name: "captureModelCatalog",
        inputs: &[("contextOnly?", "boolean"), ("pairIfEmpty?", "boolean")],
        receipt: "modelCatalogCaptured",
        delivery: Immediate,
    },
    Operation {
        name: "resolveModelInput",
        inputs: &[],
        receipt: "modelInputResolved",
        delivery: Awaited,
    },
    Operation {
        name: "rejectModelInput",
        inputs: &[
            ("code", "'UNSUPPORTED_IMAGE_INPUT' | 'UNSUPPORTED_DOCUMENT_INPUT'"),
            ("message", "string"),
        ],
        receipt: "failure",
        delivery: Awaited,
    },
    Operation {
        name: "resolveProgramContexts",
        inputs: &[("requests", "ProgramContextRequest[]")],
        receipt: "programContextsResolved",
        delivery: Immediate,
    },
    Operation {
        name: "resolveContext",
        inputs: &[("request", "ContextSectionRequest")],
        receipt: "contextResolved",
        delivery: Immediate,
    },
    Operation {
        name: "maintain",
        inputs: &[("trigger", "Exclude<CompactionTrigger, 'manual'>")],
        receipt: "maintenanceComplete",
        delivery: Awaited,
    },
    Operation {
        name: "model",
        inputs: &[("messages", "Message[]"), ("stage?", "ModelStage")],
        receipt: "model",
        delivery: Awaited,
    },
    Operation {
        name: "checkpointModel",
        inputs: &[("messages", "Message[]"), ("stage?", "ModelStage")],
        receipt: "checkpointModel",
        delivery: Awaited,
    },
    Operation {
        name: "dispatchModel",
        inputs: &[("request", "number")],
        receipt: "model",
        delivery: Awaited,
    },
    Operation {
        name: "pull",
        inputs: &[],
        receipt: "model",
        delivery: Awaited,
    },
    Operation {
        name: "validateOutput",
        inputs: &[("text", "string")],
        receipt: "outputValidated",
        delivery: Immediate,
    },
    Operation {
        name: "closeModel",
        inputs: &[
            ("abortMessage", "string"),
            ("failure", "RequestErrorContext['failure']"),
        ],
        receipt: "modelClosed",
        delivery: Awaited,
    },
    Operation {
        name: "prepareTool",
        inputs: &[
            ("slot", "number"),
            ("tool", "number"),
            ("call", "ToolCallRequest"),
            ("turn", "number"),
            ("step", "number"),
            ("pipeline?", "ToolDeadline"),
            ("exclusiveProgram?", "true"),
        ],
        receipt: "toolPrepared",
        delivery: Immediate,
    },
    Operation {
        name: "toolPolicy",
        inputs: &[("slot", "number"), ("actions", "PolicyEffect[]")],
        receipt: "toolPolicy",
        delivery: Immediate,
    },
    Operation {
        name: "toolAfter",
        inputs: &[
            ("slot", "number"),
            ("args", "number"),
            ("policies", "number[]"),
            ("result", "ToolExecutionResult"),
            ("hook?", "Wave"),
        ],
        receipt: "toolAfter",
        delivery: Immediate,
    },
    Operation {
        name: "userInput",
        inputs: &[
            ("slot", "number"),
            ("request", "UserInputRequest"),
            ("timeoutMs?", "number"),
        ],
        receipt: "userInputSettled",
        delivery: Awaited,
    },
    Operation {
        name: "renderToolError",
        inputs: &[("failure", "ToolErrorModelInput")],
        receipt: "toolErrorRendered",
        delivery: Awaited,
    },
    Operation {
        name: "spillToolOutput",
        inputs: &[("request", "{ text: string; callId: string; toolName: string }")],
        receipt: "toolOutputSpilled",
        delivery: Awaited,
    },
    Operation {
        name: "toolPolicyAbort",
        inputs: &[("code", "'TOOL_ABORTED'"), ("slot", "number"), ("message", "string")],
        receipt: "failure",
        delivery: Immediate,
    },
    Operation {
        name: "checkpointTool",
        inputs: &[("slot", "number"), ("args", "number"), ("call", "ToolCallRequest")],
        receipt: "toolCheckpoint",
        delivery: Awaited,
    },
    Operation {
        name: "startTool",
        inputs: &[
            ("retain?", "boolean"),
            ("settle?", "number[]"),
            ("slot", "number"),
            ("args", "number"),
            ("step", "number"),
            ("turn", "number"),
            ("deadline?", "ToolDeadline"),
            ("around?", "{ action: AroundEffect; fresh: boolean }"),
            (
                "action",
                "import('./host-executor.ts').WireAction<'around' | 'launch', [ProgramAttachment?], StartedReceipt>",
            ),
        ],
        receipt: "toolStarted",
        delivery: Immediate,
    },
    Operation {
        name: "continueAround",
        inputs: &[("actions", "AroundEffect[]")],
        receipt: "aroundReceived",
        delivery: Immediate,
    },
    Operation {
        name: "settleTools",
        inputs: &[("slots", "number[]")],
        receipt: "toolsSettled",
        delivery: Immediate,
    },
    Operation {
        name: "beforeStep",
        inputs: &[
            ("stage?", "ModelStage"),
            ("turn", "number"),
            ("step", "number"),
            ("workStep", "number"),
            ("messages", "Message[]"),
        ],
        receipt: "stepDecision",
        delivery: Decision,
    },
    Operation {
        name: "requestError",
        inputs: &[
            ("turn", "number"),
            ("step", "number"),
            ("consecutiveFailures", "number"),
            ("retries", "number"),
            ("failure", "RequestErrorContext['failure']"),
        ],
        receipt: "retryDecision",
        delivery: Decision,
    },
    Operation {
        name: "terminalRecovery",
        inputs: &[("context", "Parameters<NonNullable<TurnHooks['onTerminalRecovery']>>[0]")],
        receipt: "terminalRecovered",
        delivery: Immediate,
    },
    Operation {
        name: "terminalHook",
        inputs: &[("hook", "'beforeCompletion' | 'onTurnEnd'"), ("canContinue", "boolean")],
        receipt: "terminalDecision",
        delivery: Decision,
    },
    Operation {
        name: "afterToolBatch",
        inputs: &[
            ("invoke", "boolean"),
            ("hook?", "Wave"),
            ("calls", "Parameters<NonNullable<TurnHooks['afterToolBatch']>>[0]"),
        ],
        receipt: "hookComplete",
        delivery: Awaited,
    },
    Operation {
        name: "executeTool",
        inputs: &[
            ("slot", "number"),
            ("tool", "number"),
            ("call", "ToolCallRequest"),
            ("step", "number"),
            ("turn", "number"),
        ],
        receipt: "tool",
        delivery: Immediate,
    },
    Operation {
        name: "execute",
        inputs: &[("call", "ToolCallRequest"), ("step", "number"), ("turn", "number")],
        receipt: "tool",
        delivery: Immediate,
    },
];
pub(super) const RECEIPTS: &[(&str, super::Fields)] = &[
    (
        "toolSourcesPrepared",
        &[(
            "snapshot",
            "{ tools: ReturnType<typeof toolRegistrations>; references: ToolSourceRunSnapshot['references']; requestLimit?: ReturnType<typeof modelRequestLimit> }",
        )],
    ),
    (
        "modelCatalogCaptured",
        &[(
            "snapshot",
            "{ paired?: boolean; tools: ReturnType<typeof toolRegistrations>; requestLimit?: ReturnType<typeof modelRequestLimit>; programFacts?: ReturnType<typeof programToolFacts>; catalogRef?: { version: number; generations: number[] }; programRequestWidth?: ReturnType<typeof programRequestWidths>['programRequestWidth'] }",
        )],
    ),
    (
        "modelInputResolved",
        &[
            ("model", "string"),
            ("modalities", "readonly ModelModality[] | undefined"),
        ],
    ),
    ("programContextsResolved", &[("replies", "ContextSectionReply[]")]),
    ("contextResolved", &[("reply", "ContextSectionReply")]),
    ("maintenanceComplete", &[("failed", "boolean")]),
    ("outputValidated", &[("valid", "boolean")]),
    ("checkpointModel", &[("failure?", "string")]),
    ("toolDeadline", &[]),
    ("toolPrepared", &[("preparation", "ToolPreparation")]),
    ("toolPolicy", &[("receipts", "PolicyReceipt[]")]),
    ("toolAfter", &[("review", "Review"), ("hook?", "LifecycleReceipt")]),
    ("userInputSettled", &[("answer", "UserInputReceipt")]),
    ("toolErrorRendered", &[("text?", "string | undefined")]),
    (
        "toolOutputSpilled",
        &[(
            "record?",
            "{ noticeBytes: string; retrieval: string | null; locator: string | null; bytes: number | null } | undefined",
        )],
    ),
    ("toolCheckpoint", &[("failure?", "string")]),
    ("toolStarted", &[]),
    ("lifecycleAdmission", &[("reply", "LifecycleReceipt")]),
    ("aroundReceived", &[("receipts", "AroundReceipt[]")]),
    (
        "stepDecision",
        &[
            ("decision", "StepDecision | null"),
            ("events", "AgentMaintenanceEvent[]"),
        ],
    ),
    (
        "retryDecision",
        &[("decision", "'retry' | 'fail'"), ("events", "AgentMaintenanceEvent[]")],
    ),
    ("hookComplete", &[("hook?", "LifecycleReceipt")]),
    ("terminalRecovered", &[("formatted", "string | null")]),
    ("terminalDecision", &[("decision", "TurnEndDecision | null")]),
    ("toolsSettled", &[("results", "ToolSettlement[]")]),
    ("tool", &[("result", "ToolReply")]),
    (
        "failure",
        &[
            ("error", "number"),
            ("diagnostic", "FailureDiagnostic"),
            ("callId?", "string"),
        ],
    ),
];

pub(super) fn imports(m: &mut Module) {
    m.import("import type", &["toolRegistrations"], "./run-registrations.ts");
    m.import(
        "import type",
        &["ToolSourceRunSnapshot"],
        "../../agent/tool/source-types.ts",
    );
    m.import(
        "import type",
        &["modelRequestLimit", "programRequestWidths"],
        "./run-model-input.ts",
    );
    m.import(
        "import type",
        &["MemoryStoreRequest", "MemoryStoreCompletion"],
        "./run-memory-store-effect.ts",
    );
    m.import(
        "import type",
        &["ContextSectionReply", "ContextSectionRequest"],
        "./run-context-section.ts",
    );
    m.import("import type", &["ProgramContextRequest"], "./run-program-contexts.ts");
    m.import(
        "import type",
        &[
            "AgentMaintenanceEvent",
            "CompactionTrigger",
            "RequestErrorContext",
            "StepDecision",
            "TurnEndDecision",
            "TurnHooks",
        ],
        "../../agent/loop/event-types.ts",
    );
    m.import(
        "import type",
        &["ToolCallRequest"],
        "../../agent/tool/pipeline-contract.ts",
    );
    m.import("import type", &["UserInputRequest"], "../../agent/mode/user-input.ts");
    m.import("import type", &["ToolErrorDisposition"], "../../agent/tool/errors.ts");
    m.import("import type", &["UserInputReceipt"], "./run-user-input-effect.ts");
    m.import(
        "import type",
        &["ToolExecutionResult"],
        "../../agent/tool/definition.ts",
    );
    m.import("import type", &["ToolErrorModelInput"], "../../agent/tool/errors.ts");
    m.import(
        "import type",
        &["AroundEffect", "AroundReceipt"],
        "./run-tool-around.ts",
    );
    m.import("import type", &["LifecycleAdmission"], "./run-lifecycle-admission.ts");
    m.import(
        "import type",
        &["Wave", "Accepted as LifecycleReceipt"],
        "./run-lifecycle-wave.ts",
    );
    m.import("import type", &["Review"], "./run-tool-after.ts");
    m.import("import type", &["ModelModality"], "../../contract/index.ts");
    m.import("import type", &["Message"], "../../message/index.ts");
    m.import("import type", &["ProgramAttachment"], "./run-program-host.ts");
    m.import("import type", &["programToolFacts"], "./run-program-capabilities.ts");
    m.import(
        "import type",
        &["ToolPreparation", "ToolReply"],
        "./run-engine-tools.ts",
    );
    m.import("import type", &["ModelStage"], "./run-model-input.ts");
    m.import("import type", &["ToolDeadline"], "./run-tool-deadline.ts");
    m.import(
        "import type",
        &["PolicyEffect", "PolicyReceipt"],
        "./run-tool-policy.ts",
    );
    m.import(
        "import type",
        &["ModelClosed", "ModelCompletion"],
        "./run-engine-model.ts",
    );
}

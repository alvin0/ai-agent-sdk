//! Fields received from host callbacks.
pub(in super::super) const RECEIPTS: &[(&str, super::super::Fields)] = &[
    (
        "toolSourcesPrepared",
        &[(
            "snapshot",
            concat!(
                "{ tools: ReturnType<typeof toolRegistrations>; references: ",
                "ToolSourceRunSnapshot['references']; requestLimit?: ReturnType<typeof modelRequestLimit> }",
            ),
        )],
    ),
    (
        "modelCatalogCaptured",
        &[(
            "snapshot",
            concat!(
                "{ paired?: boolean; tools: ReturnType<typeof toolRegistrations>; requestLimit?: ",
                "ReturnType<typeof modelRequestLimit>; programFacts?: ReturnType<typeof programToolFacts>; ",
                "catalogRef?: { version: number; generations: number[] }; programRequestWidth?: ",
                "ReturnType<typeof programRequestWidths>['programRequestWidth'] }",
            ),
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
    ("finalPrompted", &[("message?", "unknown")]),
    ("finalConfirmed", &[("confirmed", "boolean")]),
    ("checkpointModel", &[("failure?", "string")]),
    ("toolDeadline", &[("unheard?", "true")]),
    ("toolPrepared", &[("preparation", "ToolPreparation")]),
    ("toolPolicy", &[("receipts", "PolicyReceipt[]")]),
    ("toolAfter", &[("review", "Review"), ("hook?", "LifecycleReceipt")]),
    ("userInputOpened", &[]),
    ("userInputSettled", &[("answer", "UserInputReceipt")]),
    ("toolErrorRendered", &[("text?", "string | undefined")]),
    (
        "toolOutputSpilled",
        &[(
            "record?",
            concat!(
                "{ noticeBytes: string; retrieval: string | null; locator: string | null; bytes: number | ",
                "null } | undefined",
            ),
        )],
    ),
    ("toolCheckpoint", &[("failure?", "string")]),
    ("toolStarted", &[]),
    ("lifecycleAdmission", &[("reply", "LifecycleReceipt")]),
    (
        "stepDecision",
        &[
            ("decision", "StepDecision | null"),
            ("events", "AgentMaintenanceEvent[]"),
        ],
    ),
    (
        "retryDecision",
        &[
            ("decision", "'retry' | 'fail'"),
            ("events", "AgentMaintenanceEvent[]"),
            ("failure?", "Fault"),
        ],
    ),
    ("hookComplete", &[("hook?", "LifecycleReceipt")]),
    ("listened", &[]),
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

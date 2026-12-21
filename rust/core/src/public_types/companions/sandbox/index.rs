publish_exports! {
    emit_0 bindings [
        [type SandboxApproval],
        [type SandboxApprovalGrant],
        [type SandboxApprovalScope],
    ]
}

publish_exports! {
    emit_1 bindings [
        [type ExecCapability],
        [type ExecClassification],
        [type ExecOutcome],
    ]
}

publish_exports! {
    emit_2 bindings [
        [type FileSystemAccess],
        [type FileSystemEntry],
    ]
}

publish_exports! {
    emit_3 named [
        [NetworkEnforcement],
        [NetworkMode],
    ] from "./network.ts"
}

publish_exports! {
    emit_4 named [
        [ConfinedSandboxMode],
        [SandboxEnforcement],
        [SandboxMode],
    ] from "./mode.ts"
}

publish_exports! {
    emit_5 named [
        [PathFlavor],
    ] from "./path.ts"
}

publish_exports! {
    emit_6 bindings [
        [type CommandOutcome],
        [type RunnerFailureRule],
        [type SandboxClassification],
        [type SandboxClassificationInput],
        [type SandboxOutcomeKind],
    ]
}

publish_exports! {
    emit_7 named [
        [SandboxExecutionPolicy],
        [SandboxPolicy],
        [SandboxPolicyDefaults],
        [SandboxPolicyRequest],
    ] from "./policy.ts"
}

publish_exports! {
    emit_8 named [
        [ConfinedArgv],
        [FsFence],
        [PathResolver],
        [SandboxProvider],
    ] from "./provider.ts"
}

publish_exports! {
    emit_9 named [
        [GrantLayer],
        [GrantOrigin],
        [WritableRootOptions],
        [WritableRootSet],
    ] from "./roots.ts"
}

publish_exports! {
    emit_10 named [
        [ResourceBreach],
        [ResourceEnforcement],
        [ResourceLimits],
        [ResourceUsage],
    ] from "./resources.ts"
}

publish_exports! {
    emit_11 named [
        [SandboxViolation],
        [SandboxViolationBackend],
        [SandboxViolationReason],
    ] from "./violation.ts"
}

literals! {
    #[doc = "The enforcement layer that observed a violation."]
    exported named SandboxViolationBackend {
        Bwrap => "bwrap",
        Seatbelt => "seatbelt",
        WindowsAcl => "windows-acl",
        Fence => "fence",
        Custom => "custom",
    }
}

literals! {
    #[doc = "Why a file effect was refused, normalized across backend dialects."]
    exported named SandboxViolationReason {
        OperationNotPermitted => "operation-not-permitted",
        PermissionDenied => "permission-denied",
        ReadOnlyFilesystem => "read-only-filesystem",
        PolicyDenied => "policy-denied",
        RunnerFailure => "runner-failure",
    }
}

record! {
    #[doc = "One observed violation, retaining the evidence that identified it."]
    exported named data SandboxViolation {
        readonly backend: SandboxViolationBackend => "backend";
        readonly reason: SandboxViolationReason => "reason";
        readonly mode: String => "mode";
        #[doc = "The path involved, when the backend named one."]
        readonly path: String => "path", "Option::is_none";
        #[doc = "Bounded evidence excerpt; never the whole output."]
        readonly snippet: String => "snippet";
    }
}

publish! {
    emit_0
    imports []
    items [
        SandboxViolationBackend,
        SandboxViolationReason,
        SandboxViolation,
    ]
}

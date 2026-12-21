use super::super::super::*;

literals! {
    #[doc = "What a command does to the machine, in increasing order of consequence."]
    exported named ExecCapability {
        Observe => "observe",
        Use => "use",
        Modify => "modify",
        ServiceControl => "service-control",
        PackageInstall => "package-install",
        Privilege => "privilege",
        Credential => "credential",
        Critical => "critical",
        Unknown => "unknown",
    }
}

literals! {
    #[doc = "What a harness should do with a command carrying that capability."]
    exported named ExecOutcome {
        Allow => "allow",
        AllowScoped => "allow-scoped",
        AskApproval => "ask-approval",
        Deny => "deny",
    }
}

record! {
    #[doc = "One classified command, and why it was classified that way."]
    exported named data ExecClassification {
        readonly capability: ExecCapability => "capability";
        readonly outcome: ExecOutcome => "outcome";
        #[doc = "The program the decision was made about, after unwrapping."]
        readonly program: String => "program";
        #[doc = "Why, in terms a person approving it can check."]
        readonly reason: String => "reason";
        #[doc = "Every command found inside a shell string or chain, already classified."]
        readonly parts: ReadonlyArray<ExecClassification> => "parts";
    }
}

publish! {
    emit_0
    imports []
    items [
        ExecCapability,
        ExecOutcome,
        ExecClassification,
    ]
}

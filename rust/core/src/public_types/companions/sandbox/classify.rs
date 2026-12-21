use super::super::super::*;

record! {
    #[doc = "Evidence that a runner failed before it executed the wrapped command."]
    exported named data RunnerFailureRule {
        #[doc = "Nonzero exits this rule may match; omitted permits any nonzero exit."]
        readonly allowed_exit_codes: ReadonlyArray<f64> => "allowedExitCodes", "Option::is_none";
        #[doc = "Case-insensitive substrings identifying a fatal runner diagnostic."]
        readonly fatal_signatures: ReadonlyArray<String> => "fatalSignatures";
        #[doc = "Benign lines removed by exact, case-insensitive full-line equality first."]
        readonly informational_lines: ReadonlyArray<String> => "informationalLines", "Option::is_none";
        #[doc = "Substrings that disqualify a line from proving runner failure, applied"]
        #[doc = "before {@link fatalSignatures}. A runner reports the child's failed `exec`"]
        #[doc = "under its own name and often its own exit code, so the prefix that"]
        #[doc = "identifies its diagnostics also matches an ordinary missing program; this"]
        #[doc = "is how that one case is carved back out."]
        readonly excluded_signatures: ReadonlyArray<String> => "excludedSignatures", "Option::is_none";
    }
}

literals! {
    #[doc = "What a finished confined command turned out to be."]
    exported named SandboxOutcomeKind {
        Success => "success",
        RunnerFailure => "runner-failure",
        Denied => "denied",
        CommandFailure => "command-failure",
    }
}

record! {
    #[doc = "The observable result of spawning a confined argv."]
    exported named data CommandOutcome {
        #[doc = "Process exit code; a signalled process reports its conventional code."]
        readonly exit_code: f64 => "exitCode";
        #[doc = "Stderr text as produced, never rewritten by classification."]
        readonly stderr: String => "stderr";
        #[doc = "Terminating signal name, when the host reports one."]
        readonly signal: Either<String, Null> => "signal", "Option::is_none";
        #[doc = "Whether the runner reported, on a channel of its own, that it executed the"]
        #[doc = "command. Stderr cannot answer this: the runner and the command share that"]
        #[doc = "stream, so a command can print the runner's fatal signature and exit with"]
        #[doc = "the runner's code, and claim it never ran. When this is `true` no"]
        #[doc = "runner-failure rule applies, because the claim is already contradicted by"]
        #[doc = "evidence the command could not write."]
        readonly child_started: bool => "childStarted", "Option::is_none";
    }
}

record! {
    #[doc = "Evidence a consumer needs to classify one confined command's outcome."]
    exported named data SandboxClassificationInput {
        #[doc = "Denial dialect of the backend that actually wrapped this command."]
        readonly denial_signatures: ReadonlyArray<String> => "denialSignatures";
        #[doc = "Structured runner-failure evidence for that same backend."]
        readonly runner_failure_rules: ReadonlyArray<RunnerFailureRule> => "runnerFailureRules";
    }
}

record! {
    #[doc = "A classified outcome plus the stderr line that proved it."]
    exported named data SandboxClassification {
        readonly kind: SandboxOutcomeKind => "kind";
        #[doc = "The stderr line that matched, kept verbatim for the caller to surface."]
        readonly evidence: String => "evidence", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        RunnerFailureRule,
        SandboxOutcomeKind,
        CommandOutcome,
        SandboxClassificationInput,
        SandboxClassification,
    ]
}

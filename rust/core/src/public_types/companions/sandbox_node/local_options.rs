use super::super::super::*;
use super::super::sandbox::provider::PathResolver;

external! { data AliasScanOptions => TypeAliasScanOptions }
external! { data SandboxEnforcement => TypeSandboxEnforcement }

record! {
    #[doc = "Provider configuration; every field has a working default."]
    exported named host LocalSandboxOptions {
        #[doc = "Platform identifier; defaults to the running one. Injectable for tests."]
        readonly platform: String => "platform", "Option::is_none";
        #[doc = "Temp roots `workspace-write` grants alongside the workspace. Empty by"]
        #[doc = "default: the host temp directory is shared with other processes, so it is"]
        #[doc = "an opt-in grant rather than a silent one. A consumer whose commands need"]
        #[doc = "`TMPDIR` passes {@link defaultTempRoots}."]
        readonly temp_roots: ReadonlyArray<String> => "tempRoots", "Option::is_none";
        #[doc = "Run the functional probe before selecting a rung. Default `true`."]
        readonly probe: bool => "probe", "Option::is_none";
        #[doc = "Timeout for each functional probe. Default 5s."]
        readonly probe_timeout_ms: f64 => "probeTimeoutMs", "Option::is_none";
        #[doc = "Operator override: a custom runner argv that accepts bwrap-compatible"]
        #[doc = "profile arguments. It skips probing and is trusted to confine honestly, so"]
        #[doc = "its own failure dialect must be supplied alongside it."]
        readonly runner_command: ReadonlyArray<String> => "runnerCommand", "Option::is_none";
        #[doc = "Stderr substrings identifying the custom runner's own fatal diagnostics."]
        readonly runner_failure_signatures: ReadonlyArray<String> => "runnerFailureSignatures", "Option::is_none";
        #[doc = "Filesystem facts; defaults to the real filesystem. Injectable for tests."]
        readonly resolver: PathResolver => "resolver", "Option::is_none";
        #[doc = "Hide credential stores and host daemon sockets from every execution."]
        #[doc = "On by default: reading is otherwise unconfined, and connecting to a daemon"]
        #[doc = "socket is not a file write, so both pass straight through a write boundary."]
        readonly harden_defaults: bool => "hardenDefaults", "Option::is_none";
        #[doc = "Permit writes to a file whose inode carries another name. Off by default."]
        readonly allow_aliased_writes: bool => "allowAliasedWrites", "Option::is_none";
        #[doc = "Scan the granted roots for hard links and close them in the kernel profile."]
        #[doc = ""]
        #[doc = "On by default. A path boundary cannot see that two names share an inode, so"]
        #[doc = "without this the fence refuses an aliased write while the profile permits"]
        #[doc = "it — the boundary then depends on which layer the caller went through. The"]
        #[doc = "cost is a walk of the writable roots per call; a scan that hits its bound"]
        #[doc = "reports `partial`, because it cannot prove the absence of an alias."]
        readonly mask_aliased_inodes: bool => "maskAliasedInodes", "Option::is_none";
        #[doc = "Bounds for the hard-link walk; primarily useful for deterministic policy."]
        readonly alias_scan_options: AliasScanOptions => "aliasScanOptions", "Option::is_none";
        #[doc = "Refuse to confine unless the selected rung reaches at least this level."]
        #[doc = ""]
        #[doc = "`partial` is a real state, not a caveat: a bubblewrap rung without its own"]
        #[doc = "`/proc` lets a command reach outside the mounts through another process's"]
        #[doc = "procfs entry. A deployment that cannot accept that says so here and gets"]
        #[doc = "`SANDBOX_UNAVAILABLE` instead of a boundary it did not agree to."]
        readonly require_enforcement: SandboxEnforcement => "requireEnforcement", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[PathResolver], [SandboxEnforcement]] from "@alvin0/ai-agent-sdk-sandbox";
        mixed [[type AliasScanOptions]] from "./aliases.ts";
    ]
    items [
        LocalSandboxOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeAliasScanOptions => "AliasScanOptions",
        TypeSandboxEnforcement => "SandboxEnforcement",
    }
}

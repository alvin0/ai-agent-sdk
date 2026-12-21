use super::super::super::*;
use super::super::sandbox::classify::RunnerFailureRule;
use super::super::sandbox::policy::SandboxPolicy;

external! { data NetworkEnforcement => TypeNetworkEnforcement }
external! { data SandboxEnforcement => TypeSandboxEnforcement }

record! {
    #[doc = "The argv to spawn in place of the caller's own, plus how to read its result."]
    exported named data ConfinedArgv {
        #[doc = "The wrapped argv: runner, profile arguments, separator, caller's argv."]
        readonly argv: ReadonlyArray<String> => "argv";
        #[doc = "How completely the selected backend enforces this policy's file effects."]
        readonly enforcement: SandboxEnforcement => "enforcement";
        #[doc = "How completely it enforces the policy's network reach. `none` means the"]
        #[doc = "command can reach whatever the host can, whatever the policy asked for —"]
        #[doc = "a separate fact from file enforcement, because a host can provide one"]
        #[doc = "mechanism and not the other."]
        readonly network_enforcement: NetworkEnforcement => "networkEnforcement";
        #[doc = "Identifier of the backend that produced this wrap."]
        readonly backend: String => "backend";
        #[doc = "The selected backend's denial DIALECT: the stderr substrings a file effect"]
        #[doc = "denied by THIS backend produces. Matched instead of a cross-backend union,"]
        #[doc = "which would claim denials this backend never emits."]
        readonly denial_signatures: ReadonlyArray<String> => "denialSignatures";
        #[doc = "Structured evidence that the runner failed before the command ran."]
        readonly runner_failure_rules: ReadonlyArray<RunnerFailureRule> => "runnerFailureRules";
        #[doc = "Environment additions marking the confinement for child processes."]
        readonly env: Readonly<Record<String, String>> => "env";
        #[doc = "File descriptor the runner reports its own status on, when it has one."]
        #[doc = ""]
        #[doc = "The consumer must give the spawned process a pipe at this descriptor and"]
        #[doc = "read it back: it is the only channel a confined command cannot write to,"]
        #[doc = "and therefore the only evidence that distinguishes a runner that failed"]
        #[doc = "from a command claiming the runner failed."]
        readonly status_fd: f64 => "statusFd", "Option::is_none";
    }
}

record! {
    #[doc = "In-process path fence. It governs file effects a tool performs itself, which"]
    #[doc = "no process sandbox can see, and is the only enforcement available on a"]
    #[doc = "platform without a process backend."]
    exported named host FsFence {
        #[doc = "Throw `SandboxDeniedError` unless the path may be written."]
        method assert_writable: JsFn<(Arg<symbols::Path, String>,), Promise<Void>> => "assertWritable";
        #[doc = "Whether the path may be written, without throwing."]
        method is_writable: JsFn<(Arg<symbols::Path, String>,), Promise<bool>> => "isWritable";
        #[doc = "Whether the path may be read; `deny` carve-outs make this false."]
        method is_readable: JsFn<(Arg<symbols::Path, String>,), Promise<bool>> => "isReadable";
        #[doc = "The roots this fence permits writes under, for surfacing to a caller."]
        readonly writable_roots: ReadonlyArray<String> => "writableRoots";
        #[doc = "Whether the path's inode carries another name this policy never examined."]
        method is_aliased: JsFn<(Arg<symbols::Path, String>,), Promise<bool>> => "isAliased";
    }
}

record! {
    #[doc = "Abstract process-sandbox service. `confine` must return an enforcing argv or"]
    #[doc = "fail closed; silent unconfined passthrough is forbidden."]
    exported named host SandboxProvider {
        #[doc = "Stable identifier of this provider implementation."]
        readonly id: String => "id";
        #[doc = "Wrap `argv` so it executes confined under `policy` on this host."]
        #[doc = "@param argv - the exact argv the caller is about to spawn, NOT a shell"]
        #[doc = "  string; a shell-shaped consumer passes `['bash', '-c', command]`."]
        #[doc = "@param policy - the file-effect policy this execution runs under."]
        #[doc = "@returns the argv to spawn instead, plus its enforcement and dialects."]
        method confine:
            JsFn<
                (Arg<symbols::Argv, ReadonlyArray<String>>, Arg<symbols::Policy, SandboxPolicy>),
                Promise<ConfinedArgv>,
            > => "confine";
        #[doc = "Build the in-process fence for the same policy the backends receive."]
        method fence: JsFn<(Arg<symbols::Policy, SandboxPolicy>,), FsFence> => "fence";
    }
}

record! {
    #[doc = "Filesystem facts the Universal contract cannot read for itself."]
    exported named host PathResolver {
        #[doc = "Canonical path with symlinks resolved, for the nearest existing ancestor."]
        method realpath: JsFn<(Arg<symbols::Path, String>,), Promise<String>> => "realpath";
        #[doc = "Whether the path currently exists."]
        method exists: JsFn<(Arg<symbols::Path, String>,), Promise<bool>> => "exists";
        #[doc = "The target of a symbolic link, or `undefined` when the path is not one."]
        #[doc = ""]
        #[doc = "Existence has to be judged without following links: a link pointing at a"]
        #[doc = "path that does not exist yet still exists itself, and treating it as absent"]
        #[doc = "makes the resolver judge the link's own name instead of where it leads —"]
        #[doc = "which is inside the workspace, and therefore writable."]
        method read_link:
            JsFn<(Arg<symbols::Path, String>,), Promise<Either<String, Undefined>>> => "readLink", "Option::is_none";
        #[doc = "How many names refer to this file's inode, when the host can say."]
        #[doc = ""]
        #[doc = "A path boundary cannot see a hard link: two names for one inode, one inside"]
        #[doc = "the workspace and one outside, let a write reach past the boundary through"]
        #[doc = "the inside name. A count above one means the file is reachable under"]
        #[doc = "another name this policy never examined."]
        method hard_link_count: JsFn<(Arg<symbols::Path, String>,), Promise<f64>> => "hardLinkCount", "Option::is_none";
    }
}

publish! {
    emit_0
    #[doc = "The abstract sandbox seam: one wrap function and one in-process fence."]
    imports [
        type_only [[RunnerFailureRule]] from "./classify.ts";
        type_only [[SandboxEnforcement]] from "./mode.ts";
        type_only [[NetworkEnforcement]] from "./network.ts";
        type_only [[SandboxPolicy]] from "./policy.ts";
    ]
    items [
        ConfinedArgv,
        FsFence,
        SandboxProvider,
        PathResolver,
    ]
}

pub mod symbols {
    symbols! {
        Argv => "argv",
        Path => "path",
        Policy => "policy",
        TypeNetworkEnforcement => "NetworkEnforcement",
        TypeSandboxEnforcement => "SandboxEnforcement",
    }
}

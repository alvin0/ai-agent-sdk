use super::super::super::*;

external! { data ConfinedSandboxMode => TypeConfinedSandboxMode }
external! { data FileSystemAccess => TypeFileSystemAccess }
external! { data FileSystemEntry => TypeFileSystemEntry }
external! { data NetworkMode => TypeNetworkMode }
external! { data SandboxApproval => TypeSandboxApproval }
external! { data SandboxMode => TypeSandboxMode }

record! {
    #[doc = "The complete file-effect policy resolved for one capability call."]
    exported named data SandboxExecutionPolicy {
        #[doc = "The file-effect mode this execution runs under."]
        readonly mode: SandboxMode => "mode";
        #[doc = "Absolute root directory `workspace-write` may write under."]
        readonly workspace_root: String => "workspaceRoot";
        #[doc = "Nested carve-outs layered over the mode's base grant."]
        readonly entries: ReadonlyArray<FileSystemEntry> => "entries", "Option::is_none";
        #[doc = "Untrusted per-call carve-outs, kept separate so they can only intersect."]
        readonly restrictions: ReadonlyArray<FileSystemEntry> => "restrictions", "Option::is_none";
        #[doc = "Carve-outs carried by a minted approval and therefore allowed to widen."]
        readonly approved_entries: ReadonlyArray<FileSystemEntry> => "approvedEntries", "Option::is_none";
        #[doc = "The access in force where no layer applies."]
        #[doc = ""]
        #[doc = "`read` — the default — means the host is readable and a policy closes"]
        #[doc = "paths one at a time, which is a deny-list: it protects what someone"]
        #[doc = "remembered to name. `deny` inverts that into an allow-list, where nothing"]
        #[doc = "is readable until an entry says so, and a path nobody thought about is"]
        #[doc = "closed rather than open."]
        readonly baseline: FileSystemAccess => "baseline", "Option::is_none";
        #[doc = "What this execution may reach over the network. Independent of"]
        #[doc = "{@link SandboxExecutionPolicy.mode}, which governs file effects only."]
        readonly network: NetworkMode => "network", "Option::is_none";
        #[doc = "Opaque calling-session identity; backends key per-session state off it."]
        readonly session_id: String => "sessionId", "Option::is_none";
    }
}

record! {
    #[doc = "A policy narrowed to a confining mode — the only shape a provider accepts."]
    #[doc = "Resolution happens at the consumer boundary; the provider treats what it"]
    #[doc = "receives as fully specified and never re-defaults anything."]
    exported named data SandboxPolicy
        extends [SandboxExecutionPolicy]
        flatten [base: SandboxExecutionPolicy] {
        readonly mode: ConfinedSandboxMode => "mode";
    }
}

record! {
    #[doc = "Inputs that select the policy for one capability call."]
    #[doc = ""]
    #[doc = "`mode` and `entries` are the UNTRUSTED half: they arrive from whatever asked"]
    #[doc = "for the execution, which in an agent is a model-authored tool payload. They"]
    #[doc = "may only narrow. Widening lives behind {@link approval}, which a tool payload"]
    #[doc = "cannot contain because it is a capability rather than data."]
    exported named data SandboxPolicyRequest {
        #[doc = "The mode the caller asks for. Honoured only when it is at least as strict"]
        #[doc = "as the session's own mode — a request can tighten its own execution, never"]
        #[doc = "loosen it."]
        readonly mode: SandboxMode => "mode", "Option::is_none";
        #[doc = "The calling session's mode, as last logged for that session."]
        readonly session_mode: SandboxMode => "sessionMode", "Option::is_none";
        #[doc = "The calling session's immutable cwd; becomes the workspace boundary."]
        readonly cwd: String => "cwd", "Option::is_none";
        #[doc = "Carve-outs the caller asks for. Restrictions only: a `write` entry here is"]
        #[doc = "an escalation attempt and is refused, because granting write to `.git` or"]
        #[doc = "`~/.ssh` defeats the boundary just as completely as raising the mode."]
        readonly entries: ReadonlyArray<FileSystemEntry> => "entries", "Option::is_none";
        #[doc = "The network reach the caller asks for; honoured only when it narrows."]
        readonly network: NetworkMode => "network", "Option::is_none";
        #[doc = "An approval minted by `approveSandboxEscalation`; the only way to widen."]
        readonly approval: SandboxApproval => "approval", "Option::is_none";
        #[doc = "Opaque calling-session identity."]
        readonly session_id: String => "sessionId", "Option::is_none";
    }
}

record! {
    #[doc = "Deployment-level fallbacks applied when a request omits them."]
    exported named data SandboxPolicyDefaults {
        #[doc = "Mode for calls that carry neither an override nor a session mode."]
        readonly mode: SandboxMode => "mode";
        #[doc = "Workspace root for agentless calls and sessions without a cwd."]
        readonly workspace_root: String => "workspaceRoot";
        #[doc = "Carve-outs that always apply, before request-supplied ones."]
        readonly entries: ReadonlyArray<FileSystemEntry> => "entries", "Option::is_none";
        #[doc = "Access where no layer applies; see {@link SandboxExecutionPolicy.baseline}."]
        readonly baseline: FileSystemAccess => "baseline", "Option::is_none";
        #[doc = "Network reach for calls that do not narrow it. Defaults to `allow-all`,"]
        #[doc = "which is what this package did before the seam existed; a deployment"]
        #[doc = "running anything untrusted should set `deny` and widen per call."]
        readonly network: NetworkMode => "network", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        SandboxExecutionPolicy,
        SandboxPolicy,
        SandboxPolicyRequest,
        SandboxPolicyDefaults,
    ]
}

pub mod symbols {
    symbols! {
        TypeConfinedSandboxMode => "ConfinedSandboxMode",
        TypeFileSystemAccess => "FileSystemAccess",
        TypeFileSystemEntry => "FileSystemEntry",
        TypeNetworkMode => "NetworkMode",
        TypeSandboxApproval => "SandboxApproval",
        TypeSandboxMode => "SandboxMode",
    }
}

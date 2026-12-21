//! Core contract schema for `agent/tool/execution.ts`.

use crate::public_types::contracts::agent::tool::definition::ToolExecutionResult;
use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);

literals! {
    internal inline ToolExecutionCapabilitiesCancellationValue {
        Cooperative => "cooperative",
        Forced => "forced",
    }
}

literals! {
    internal inline ToolExecutionCapabilitiesFilesystemValue {
        Host => "host",
        Restricted => "restricted",
        None => "none",
    }
}

literals! {
    internal inline ToolExecutionCapabilitiesCleanupValue {
        BestEffort => "best-effort",
        Guaranteed => "guaranteed",
    }
}

record! {
    #[doc = "Claims describe what a backend actually enforces, not permissions granted by policy."]
    exported named data ToolExecutionCapabilities {
        readonly cancellation: ToolExecutionCapabilitiesCancellationValue => "cancellation";
        readonly filesystem: ToolExecutionCapabilitiesFilesystemValue => "filesystem";
        readonly network: ToolExecutionCapabilitiesFilesystemValue => "network";
        readonly cleanup: ToolExecutionCapabilitiesCleanupValue => "cleanup";
    }
}

record! {
    exported named host ToolExecutionRequest {
        readonly operation_id: String => "operationId";
        readonly tool_name: String => "toolName";
        readonly args: Unknown => "args";
        #[doc = "Trusted host identity; never sourced from model arguments."]
        readonly identity: JsonObject => "identity";
        readonly signal: AbortSignal => "signal";
    }
}

record! {
    exported named host ToolExecutionBackend {
        readonly id: String => "id";
        readonly capabilities: ToolExecutionCapabilities => "capabilities";
        method execute: JsFn<(Arg<symbols::Request, ToolExecutionRequest>, Arg<symbols::Local, JsFn<(),
            Promise<ToolExecutionResult>>>,), Promise<ToolExecutionResult>> => "execute";
    }
}

record! {
    exported named data ToolOperation {
        readonly operation_id: String => "operationId";
        readonly tool_name: String => "toolName";
        readonly args: Unknown => "args";
        readonly identity: JsonObject => "identity";
    }
}

literals! {
    internal inline ToolOperationClaimClaimedStatusValue {
        Claimed => "claimed",
    }
}

record! {
    internal inline data ToolOperationClaimClaimedShape {
        readonly status: ToolOperationClaimClaimedStatusValue => "status";
    }
}

literals! {
    internal inline ToolOperationClaimCompletedStatusValue {
        Completed => "completed",
    }
}

record! {
    internal inline data ToolOperationClaimCompletedShape {
        readonly status: ToolOperationClaimCompletedStatusValue => "status";
        readonly operation: ToolOperation => "operation";
        readonly result: ToolExecutionResult => "result";
    }
}

literals! {
    internal inline ToolOperationClaimUnknownStatusValue {
        Unknown => "unknown",
    }
}

record! {
    internal inline data ToolOperationClaimUnknownShape {
        readonly status: ToolOperationClaimUnknownStatusValue => "status";
        readonly operation: ToolOperation => "operation";
    }
}

union! {
    exported named data ToolOperationClaim {
        Claimed(Box<ToolOperationClaimClaimedShape>),
        Completed(Box<ToolOperationClaimCompletedShape>),
        Unknown(Box<ToolOperationClaimUnknownShape>),
    }
}

record! {
    #[doc = "Separate from conversation memory. The host adapter must durably and atomically claim an ID."]
    #[doc = "An existing in-progress claim is unknown after restart, never implicitly retryable."]
    #[doc = "complete must persist before resolving. Reconciliation is host-owned."]
    exported named host ToolExecutionStore {
        method claim: JsFn<(Arg<symbols::Operation, ToolOperation>, Arg<symbols::Signal, AbortSignal>,),
            Promise<ToolOperationClaim>> => "claim";
        method complete: JsFn<(Arg<symbols::Operation, ToolOperation>, Arg<symbols::Result2,
            ToolExecutionResult>, Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "complete";
    }
}

publish_schema! {
    emit {
        binding([type JsonObject] "");
        section();
        link(type_only [[ToolExecutionResult]] from "./definition.ts");
        section();
        link(type_only [[ToolCallContext], [ToolInterceptor]] from "./pipeline-contract.ts");
        item(ToolExecutionCapabilities);
        item(ToolExecutionRequest);
        item(ToolExecutionBackend);
        section();
        item(ToolOperation);
        item(ToolOperationClaim);
        item(ToolExecutionStore);
    }
}

use super::super::{Module, link};

pub(super) fn hooks_adapters(module: &mut Module) {
    ts_link!(module, mixed_export [
        [appendInspectedPrompt], [finishWorkerLifecycle]
    ] from "../../internal/rust-host/agent-hook-adapters.ts");
    ts_link!(module, mixed_export [
        [inspectPendingPrompts], [submitPrompt]
    ] from "../../internal/rust-host/agent-hook-adapters.ts");
}

pub(super) fn hooks_registry(module: &mut Module) {
    link(module, true, &[], "../../internal/rust-host/agent-hook-registry.ts");
}

pub(super) fn hooks_run(module: &mut Module) {
    ts_link!(module, mixed_export [[driveWithLifecycle]] from "../../internal/rust-host/agent-hook-run.ts");
}

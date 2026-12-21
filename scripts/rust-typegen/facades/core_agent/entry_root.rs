use super::super::{Module, link};

pub(super) fn index(module: &mut Module) {
    link(module, true, &[], "./hooks/types.ts");
    ts_link!(module, type_export [
        [HookMessageEvent], [LifecycleHooksConfig]
    ] from "../internal/rust-host/agent-hook-registry.ts");
    link(module, true, &[], "./team/index.ts");
    link(module, true, &[], "./accounting/index.ts");
    link(module, true, &[], "./define/index.ts");
    link(module, true, &[], "./history/index.ts");
    link(module, true, &[], "./loop/index.ts");
    link(module, true, &[], "./memory/index.ts");
    link(module, true, &[], "./mode/index.ts");
    link(module, true, &[], "./skill/index.ts");
    link(module, true, &[], "./tool/index.ts");
    link(module, true, &[], "./trace/index.ts");
}

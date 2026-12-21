use super::*;

pub mod event_defaults;
mod input;
pub use input::*;
mod output;
pub use output::*;

publish! {
    emit_hooks
    imports [

    ]
    items [
        HookErrorInfo,
        HookBaseInput,
        ToolIdentity,
        HookEventInputMap,
        ModelSwitchInput,
        HookInput,
        HookCommonOutput,
        ContextOutput,
        BlockOutput,
        HookEventOutputMap,
        HookOutput,
        HookHandler,
        HookFailurePolicy,
        HookRegistration,
    ]
}

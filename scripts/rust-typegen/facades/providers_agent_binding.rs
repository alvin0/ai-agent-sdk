//! Runtime agent identity and team ownership binding.
use super::super::{Binding::Value, Module, link};

pub(super) fn session_binding(module: &mut Module) {
    link(
        module,
        true,
        &[
            Value("createRuntimeAgent"),
            Value("preflightRuntimeTeamMember"),
            Value("runtimeOwnsAgent"),
        ],
        "./agent-bindings.ts",
    );
}

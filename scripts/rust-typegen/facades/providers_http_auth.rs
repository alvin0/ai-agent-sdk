use super::super::Binding::Value;
use super::super::{Module, link};

pub(super) fn configurable_auth(module: &mut Module) {
    let bindings = [
        Value("unionByName"),
        Value("credential"),
        Value("authSchemeResolved"),
        Value("authEffects"),
    ];
    link(module, true, &bindings, "./auth-host.ts");
}

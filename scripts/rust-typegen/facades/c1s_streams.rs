use super::super::{Binding::Value, Module, field, link, named};
use super::a2a::{Slot, Surface};
use crate::render::{Declaration, Item, Member, MemberFormat, Type};

pub(super) fn deadline(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireA2ARustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "A2AScope",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("signal", named("AbortSignal"), true, false, &[]),
                Member {
                    name: "dispose",
                    optional: false,
                    format: MemberFormat::Method,
                    ty: Type::Callback(vec![], Box::new(named("void"))),
                    docs: &[],
                },
            ]
        }
    );
    Surface::new(
        "createA2AScope",
        &[("timeoutMs", "number"), ("parent?", "AbortSignal")],
        "A2AScope",
        "deadline",
    )
    .docs(&["Preserve native parent cancellation while owning a deadline only for active work."])
    .operation("c1sScope")
    .layout(&[Slot::Action, Slot::Params], Some("{}"))
    .emit(module);
}

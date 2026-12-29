use super::super::{Binding::Value, Module, link, named};
use super::forward::required;
use crate::render::{Declaration, Item};

pub(super) fn resources(module: &mut Module) {
    link(module, true, &[], "./resources-host.ts");
}

struct UniversalFeature;
impl Declaration for UniversalFeature {
    fn declaration() -> Item {
        use super::super::Type;
        Item::Alias {
            exported: true,
            name: "UniversalFeature",
            docs: &[],
            generic: vec![],
            ty: Type::Indexed(Box::new(Type::Query("UNIVERSAL_FEATURES")), Box::new(named("number"))),
        }
    }
}

pub(super) fn config(module: &mut Module) {
    use super::super::{
        constants_shape::{self, Value as Constant},
        emit_frozen_table,
    };
    use super::constants::{MAX_TIMER_MS, PLATFORM_MAX_RANDOM_BYTES, PLATFORM_RANDOM_ATTEMPTS, UNIVERSAL_FEATURES};
    use super::forward::{Forward, Slot::Boolean, Target::ValidateNumber};
    link(module, false, &[Value("leafPolicy")], "../internal/rust-host/leaf.ts");
    emit_frozen_table(
        module,
        "PLATFORM_LIMITS",
        [
            ("maxTimeoutMs", MAX_TIMER_MS, false),
            ("randomAttempts", PLATFORM_RANDOM_ATTEMPTS, false),
            ("maxRandomBytes", PLATFORM_MAX_RANDOM_BYTES, false),
        ]
        .into_iter(),
    );
    constants_shape::emit(
        module,
        true,
        "UNIVERSAL_FEATURES",
        None,
        Constant::Array(UNIVERSAL_FEATURES.into_iter().map(Constant::Text).collect())
            .narrow()
            .freeze(),
    );
    module.item::<UniversalFeature>();
    let mut check = Forward::new(
        "timeoutValue",
        vec![required("value", "number"), required("allowZero", "boolean")],
        named("number"),
        ValidateNumber {
            dispatcher: "leafPolicy",
            operation: "timeout",
            value: "value",
            option: "allowZero",
        },
        vec![],
    );
    check.defaults = vec![("allowZero", Boolean(false))];
    check.emit(module);
}

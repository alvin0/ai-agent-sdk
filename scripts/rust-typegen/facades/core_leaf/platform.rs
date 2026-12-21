use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, field, link, named,
};
use super::forward::{Slot::Ref, array, callback, required};
use super::handle::{BoundClass, Method, binding};
use crate::render::{Declaration, Item, MemberFormat};

struct CancellationScope;
impl Declaration for CancellationScope {
    fn declaration() -> Item {
        let methods = ["cancel", "dispose"].map(|name| {
            let mut method = field(name, callback(vec![], named("void")), false, false, &[]);
            method.format = MemberFormat::Method;
            method
        });
        let mut members = vec![field("signal", named("AbortSignal"), true, false, &[])];
        members.extend(methods);
        Item::Interface {
            exported: true,
            name: "CancellationScope",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members,
        }
    }
}

pub(super) fn resources(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[ImportType("RuntimePlatform")], "./adapter.ts");
    link(
        module,
        false,
        &[Value("diagnosticErrorCode")],
        "../errors/diagnostic-code.ts",
    );
    module.item::<CancellationScope>();
    let procedure = || callback(vec![], named("void"));
    BoundClass {
        name: "RuntimeResources",
        generic: vec![],
        constructor: Some(vec![required("platform", "RuntimePlatform")]),
        readonly_param: Some("platform"),
        constructor_defaults: vec![],
        binding: binding(vec![
            ("name", named("string"), false),
            ("args", array("unknown", false), true),
        ]),
        operation: "runtimeResources",
        slots: vec![Ref("platform"), Ref("diagnosticErrorCode")],
        packet: true,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::getter("pendingTimers", named("number")),
            Method::getter("isClosed", named("boolean")),
            Method::getter("pendingListeners", named("number")),
            Method::new(
                "after",
                vec![
                    required("milliseconds", "number"),
                    Parameter::required("callback", procedure()),
                ],
                procedure(),
            ),
            Method::new(
                "onAbort",
                vec![
                    required("signal", "AbortSignal"),
                    Parameter::required("callback", procedure()),
                ],
                procedure(),
            ),
            Method::new(
                "cancellation",
                vec![
                    Parameter::required("signals", array("AbortSignal", true)),
                    Parameter::optional("timeoutMs", named("number")),
                ],
                named("CancellationScope"),
            ),
            Method::new("close", vec![], named("void")),
        ],
    }
    .emit(module);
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

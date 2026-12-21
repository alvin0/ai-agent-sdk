use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, field, link, named,
};
use super::forward::{Slot::Ref, callback, required};
use crate::render::{Declaration, Item, MemberFormat};

struct CapabilityFamily;
impl Declaration for CapabilityFamily {
    fn declaration() -> Item {
        use super::super::Type;
        Item::Alias {
            exported: true,
            name: "CoreCapabilityFamily",
            docs: &[],
            generic: vec![],
            ty: Type::KeyOf(Box::new(Type::Query("CORE_CAPABILITY_OPERATIONS"))),
        }
    }
}

struct CapabilityName;
impl Declaration for CapabilityName {
    fn declaration() -> Item {
        use super::super::Type;
        use crate::render::Syntax;
        let query = Type::Syntax(Syntax::Group(Box::new(Type::Query("CORE_CAPABILITY_OPERATIONS"))));
        let family = Type::Indexed(Box::new(query), Box::new(named("CoreCapabilityFamily")));
        Item::Alias {
            exported: true,
            name: "CoreCapabilityOperationName",
            docs: &[],
            generic: vec![],
            ty: Type::Indexed(Box::new(family), Box::new(named("number"))),
        }
    }
}

struct CapabilityInput;
impl Declaration for CapabilityInput {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "CoreCapabilityOperationInput",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("family", named("CoreCapabilityFamily"), true, false, &[]),
                field("name", named("CoreCapabilityOperationName"), true, false, &[]),
            ],
        }
    }
}

struct CapabilityOperation;
impl Declaration for CapabilityOperation {
    fn declaration() -> Item {
        use super::super::Type;
        use crate::render::Argument;
        let actions = ["success", "fail", "abort"];
        Item::Interface {
            exported: true,
            name: "CoreCapabilityOperation",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: actions
                .into_iter()
                .map(|name| {
                    let args = if name == "fail" {
                        vec![Argument {
                            name: "error",
                            rest: false,
                            optional: true,
                            ty: named("unknown"),
                        }]
                    } else {
                        vec![]
                    };
                    let mut method = field(name, Type::Callback(args, Box::new(named("void"))), false, false, &[]);
                    method.format = MemberFormat::Method;
                    method
                })
                .collect(),
        }
    }
}

pub(super) fn capability(module: &mut Module) {
    use super::super::{
        applied,
        constants_shape::{self, Value as Constant},
    };
    use super::forward::{Forward, Slot::Text, Target::Glue, generic, union};
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[ImportType("SdkLogger")], "../logging/types.ts");
    link(
        module,
        false,
        &[Value("systemMonotonicNow"), Value("systemRandomHex")],
        "./adapter.ts",
    );
    link(
        module,
        false,
        &[Value("runtimePlatformForLogger")],
        "./logger-platform.ts",
    );
    let families = super::constants::CAPABILITY_OPERATIONS
        .iter()
        .map(|&(name, operations)| {
            let operations = operations.iter().copied().map(Constant::Text).collect();
            (name, Constant::Array(operations).freeze())
        })
        .collect();
    constants_shape::emit(
        module,
        true,
        "CORE_CAPABILITY_OPERATIONS",
        None,
        Constant::Record(families).narrow().freeze(),
    );
    module.item::<CapabilityFamily>();
    module.item::<CapabilityName>();
    module.item::<CapabilityInput>();
    module.item::<CapabilityOperation>();
    constants_shape::emit(
        module,
        false,
        "defaultPlatform",
        None,
        Constant::Record(vec![
            ("monotonicNow", Constant::reference("systemMonotonicNow")),
            ("randomHex", Constant::reference("systemRandomHex")),
        ])
        .freeze(),
    );

    let target = Glue("requireRustRuntime", "capabilityOperation");
    let prefix = |action| {
        vec![
            Text(action),
            Ref("logger"),
            Ref("runtimePlatformForLogger"),
            Ref("defaultPlatform"),
        ]
    };
    let logger = || required("logger", "SdkLogger");
    let mut slots = prefix("begin");
    slots.extend([Ref("family"), Ref("name")]);
    Forward::new(
        "beginCoreCapabilityOperation",
        vec![
            logger(),
            required("family", "CoreCapabilityFamily"),
            required("name", "CoreCapabilityOperationName"),
        ],
        named("CoreCapabilityOperation"),
        target,
        slots,
    )
    .emit(module);
    for (name, action) in [
        ("runCoreCapabilitySync", "sync"),
        ("runCoreCapabilityAsync", "async"),
        ("runCoreCapabilityMaybeAsync", "maybe"),
    ] {
        let result = || {
            if action == "async" {
                applied("Promise", vec![named("T")])
            } else {
                named("T")
            }
        };
        let mut slots = prefix(action);
        slots.extend([Ref("input"), Ref("signal"), Ref("invoke")]);
        let mut run = Forward::new(
            name,
            vec![
                logger(),
                required("input", "CoreCapabilityOperationInput"),
                Parameter::required("signal", union(&["AbortSignal", "undefined"])),
                Parameter::required("invoke", callback(vec![], result())),
            ],
            result(),
            target,
            slots,
        );
        run.generic = vec![generic("T", None)];
        run.emit(module);
    }
}

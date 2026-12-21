use super::*;

pub(super) fn rust_host_index(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime"), Binding::Type("RustTask")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Type("RunRustTaskOptions")], "./executor.ts");
    link(
        module,
        false,
        &[Binding::Value("RedirectError"), Binding::Type("RustHost")],
        "./host.ts",
    );
    link(module, true, &[Binding::Value("runRustTask")], "./executor.ts");
    link(module, true, &[Binding::Value("createRustHost")], "./host.ts");
    forward(
        module,
        "asyncIterateRustTask",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("task", named("RustTask")),
                Parameter::required("host", named("RustHost")),
                Parameter::defaulted(
                    "options",
                    Type::Apply(
                        "Omit",
                        vec![
                            named("RunRustTaskOptions"),
                            Type::Union(vec![literal("onEmit"), literal("onEmitOne"), literal("onEmitMany")]),
                        ],
                    ),
                    DefaultValue::EmptyObject,
                ),
            ],
            Type::Apply("AsyncIterableIterator", vec![named("unknown")]),
        ),
        vec![],
        &["Acknowledge each emit when the consumer asks to advance past that value."],
        Invoke::Glue("requireRustRuntime", "iterateRustTask"),
        &[
            Packet::Argument("task"),
            Packet::Argument("host"),
            Packet::Argument("options"),
            Packet::Property("RedirectError", "is"),
        ],
    );
    link(module, true, &[Binding::Type("RustCallback")], "./host.ts");
}

//! Frozen configuration records whose values live in Rust constant files.

use super::super::{Binding::Value, Module, link};
use super::a2a::{Params, Slot, Surface, surfaces};

#[path = "../../../rust/core/src/delivery/constants.rs"]
mod delivery;
#[path = "../../../rust/core/src/skill/provider_constants.rs"]
mod skill;

/// `export const NAME = Object.freeze({ key: value, ... }[ as const])`.
fn record(module: &mut Module, name: &str, entries: Vec<(&str, String)>, literal: bool) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for (key, value) in entries {
        module.line(&format!("  {key}: {value},"));
    }
    module.line(if literal { "} as const)" } else { "})" });
}

fn numbers(entries: &[(&'static str, u32)]) -> Vec<(&'static str, String)> {
    entries.iter().map(|(key, value)| (*key, value.to_string())).collect()
}

fn texts(entries: &[(&'static str, &'static str)]) -> Vec<(&'static str, String)> {
    entries
        .iter()
        .map(|(key, value)| (*key, format!("'{value}'")))
        .collect()
}

pub(super) fn skill_provider(module: &mut Module) {
    module.line(&format!(
        "export const SKILL_PROVIDER_API_VERSION = {} as const",
        skill::SKILL_PROVIDER_API_VERSION
    ));
    record(
        module,
        "SKILL_PROVIDER_LIMITS",
        numbers(&skill::SKILL_PROVIDER_LIMITS),
        false,
    );
    record(module, "SKILL_ERROR_CODES", texts(&skill::SKILL_ERROR_CODES), true);
    record(
        module,
        "SKILL_PROVIDER_ERROR_CODES",
        texts(&skill::SKILL_PROVIDER_ERROR_CODES),
        true,
    );
}

pub(super) fn delivery(module: &mut Module) {
    record(module, "DELIVERY_LIMITS", numbers(&delivery::DELIVERY_LIMITS), false);
    record(
        module,
        "DELIVERY_ERROR_CODES",
        texts(&delivery::DELIVERY_ERROR_CODES),
        false,
    );
}

fn terminal(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("terminalAccounting")
        .layout(&[Slot::Action, Slot::Raw("host"), Slot::Params], None)
}

/// Delivery data validators: each forwards to the Rust `terminalAccounting` glue.
pub(super) fn delivery_data(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("DeliveryDataError")], "./data-error.ts");
    link(module, true, &[Value("DeliveryDataError")], "./data-error.ts");
    link(
        module,
        false,
        &[Value("observationPacket")],
        "../../../internal/rust-host/plain.ts",
    );
    link(module, false, &[Value("deepFreeze")], "../../../primitives/freeze.ts");
    module.line("const host = { DeliveryDataError, observationPacket, deepFreeze }");
    let value = &[("value", "unknown")];
    let scalar = |name, result| terminal(name, value, result, name);
    link(module, false, &[Value("deliveryHost")], "./terminal-host.ts");
    let generic = Surface::new(
        "deliveryData",
        &[("operation", "string"), ("...args", "unknown[]")],
        "T",
        "",
    )
    .bridge("", "deliveryHost")
    .operation("")
    .flat()
    .layout(&[Slot::Raw("operation"), Slot::Raw("host"), Slot::Raw("...args")], None)
    .generic();
    surfaces(
        module,
        vec![
            generic,
            scalar("count", "number"),
            scalar("duration", "number"),
            scalar("flag", "boolean"),
            scalar("identity", "string"),
            scalar("timestamp", "string"),
            scalar("safeCode", "string"),
            scalar("bytes", "number"),
            terminal(
                "choice",
                &[("value", "unknown"), ("values", "readonly T[]")],
                "T",
                "choice",
            )
            .generic()
            .type_param("const T")
            .generic_bound("string"),
            terminal(
                "optional",
                &[
                    ("source", "object"),
                    ("key", "string"),
                    ("convert", "(value: unknown) => T"),
                ],
                "Record<string, T>",
                "optional",
            )
            .generic(),
            terminal(
                "numericFields",
                &[("value", "unknown"), ("keys", "readonly Key[]")],
                "Readonly<Record<Key, number>>",
                "numericFields",
            )
            .generic()
            .type_param("const Key")
            .generic_bound("string"),
        ],
    );
}

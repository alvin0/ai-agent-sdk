use super::super::{Binding::Type as ImportType, Module, Signature, applied, link, named};
use super::forward::{generic, required};

pub(super) struct IdentitySet {
    pub(super) storage: &'static str,
    pub(super) value_type: &'static str,
    pub(super) tracking: &'static str,
    pub(super) generic: &'static str,
    pub(super) query: &'static str,
    pub(super) param: &'static str,
    pub(super) object_only: bool,
}

impl IdentitySet {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            storage,
            value_type,
            tracking,
            generic: type_param,
            query,
            param,
            object_only,
        } = self;
        module.line(&format!("const {storage} = new WeakSet<{value_type}>()"));
        let signature = Signature {
            generic: vec![generic(type_param, Some(value_type))],
            params: vec![required(param, type_param)],
            result: named(type_param),
        }
        .render(module);
        module.line(&format!("export function {tracking}{signature} {{"));
        if object_only {
            module.line(&format!(
                "  if (typeof {param} === 'object' && {param} !== null) {storage}.add({param})"
            ));
        } else {
            module.line(&format!("  {storage}.add({param})"));
        }
        module.line(&format!("  return {param}"));
        module.line("}");
        let query_signature = Signature::new(vec![required(param, value_type)], named("boolean")).render(module);
        module.line(&format!("export function {query}{query_signature} {{"));
        module.line(&format!("  return {storage}.has({param})"));
        module.line("}");
    }
}

pub(super) fn message(module: &mut Module) {
    link(module, false, &[ImportType("Message")], "./message.ts");
    IdentitySet {
        storage: "detached",
        value_type: "Message",
        tracking: "rememberDetachedMessage",
        generic: "T",
        query: "isDetachedMessage",
        param: "message",
        object_only: true,
    }
    .emit(module);
}

pub(super) fn usage(module: &mut Module) {
    IdentitySet {
        storage: "detachedReports",
        value_type: "object",
        tracking: "trackUsageReportRow",
        generic: "Report",
        query: "isUsageReportRow",
        param: "report",
        object_only: false,
    }
    .emit(module);
}

pub(super) fn platform(module: &mut Module) {
    link(module, false, &[ImportType("SdkLogger")], "../logging/types.ts");
    link(module, false, &[ImportType("RuntimePlatform")], "./adapter.ts");
    let table = "LOGGER_PLATFORMS";
    let value = "RuntimePlatform";
    let key = "logger";
    let key_type = "SdkLogger";
    let map_type = applied("WeakMap", vec![named("object"), named(value)]);
    let map_type = map_type.render(&mut module.counts, 0, 0);
    module.line(&format!("const {table} = new {map_type}()"));
    let bind = Signature::new(
        vec![required(key, key_type), required("platform", value)],
        named("void"),
    );
    let get = Signature::new(
        vec![required(key, key_type)],
        super::forward::union(&[value, "undefined"]),
    );
    let bind = bind.render(module);
    module.line(&format!("export function bindRuntimeLoggerPlatform{bind} {{"));
    module.line(&format!("  {table}.set({key}, platform)"));
    module.line("}");
    let get = get.render(module);
    module.line(&format!("export function runtimePlatformForLogger{get} {{"));
    module.line(&format!("  return {table}.get({key})"));
    module.line("}");
}

pub(super) fn map(module: &mut Module, name: &str, key: super::super::Type, value: super::super::Type) {
    let ty = applied("WeakMap", vec![key, value]).render(&mut module.counts, 0, 0);
    module.line(&format!("const {name} = new {ty}()"));
}

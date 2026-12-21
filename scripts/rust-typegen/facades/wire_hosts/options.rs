use super::Module;
#[path = "../../../../rust/core/src/provider_copilot/option_fields.rs"]
mod fields;

pub(super) fn emit(m: &mut Module) {
    use fields::{ADAPTER_OPTIONS, CACHE_LIMITS, EXCHANGE_OPTIONS};
    // The cache is constructed before the protocol and catalog. Its callbacks
    // can throw, so the second group must never be read speculatively.
    for (name, groups) in [
        ("captureExchange", &[EXCHANGE_OPTIONS][..]),
        ("captureAdapter", &[CACHE_LIMITS, ADAPTER_OPTIONS][..]),
    ] {
        m.line(&format!("export function {name}(options: Record<string, unknown>) {{"));
        m.line("  const fields: Record<string, unknown> = {}");
        for &(read, target) in groups.iter().flat_map(|g| g.iter()) {
            m.line(&format!(
                "  if (options.{read} !== undefined) fields.{target} = options.{read}"
            ));
        }
        m.line("  return fields");
        m.line("}");
    }
}

use crate::facades::{Module, quote};
use crate::render::{Docs, docs};

/// The Rust selector asks for a field's presence, observation, or ceiling.
pub(super) struct NumericProbe {
    pub(super) accessor: &'static str,
    pub(super) binding: &'static str,
    pub(super) presence: &'static str,
    pub(super) first_excess: &'static str,
    pub(super) limit: &'static str,
    pub(super) observation: &'static str,
    pub(super) breach: &'static str,
    pub(super) order: &'static str,
    pub(super) presence_docs: Docs,
    pub(super) excess_docs: Docs,
    pub(super) fields: &'static [(&'static str, &'static str)],
}

impl NumericProbe {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            accessor,
            binding,
            presence,
            first_excess,
            limit,
            observation,
            breach,
            order,
            presence_docs,
            excess_docs,
            fields,
        } = self;
        let columns = |pick: fn(&(&str, &str)) -> String| fields.iter().map(pick).collect::<Vec<_>>().join(", ");
        module.line(&format!(
            "const limitFields = [{}] as const",
            columns(|pair| quote(pair.0))
        ));
        module.line(&format!(
            "const usageFields = [{}] as const",
            columns(|pair| quote(pair.1))
        ));
        module.line("");
        module.line(docs(presence_docs, 0).trim_end());
        module.line(&format!("export function {presence}(limits: {limit}): boolean {{"));
        module.line(&format!("  return {accessor}().{binding}(true,"));
        module.line("    selector => Number(limits[limitFields[Math.floor(selector / 3)]!] !== undefined)) !== 0");
        module.line("}");
        module.line("");
        module.line(docs(excess_docs, 0).trim_end());
        module.line(&format!(
            "export function {first_excess}(usage: {observation}, limits: {limit}): {breach} | undefined {{"
        ));
        module.line(&format!(
            "  const result = {accessor}().{binding}(false, selector => {{"
        ));
        module.line("    const index = Math.floor(selector / 3)");
        module.line("    const field = limitFields[index]!");
        module.line("    if (selector % 3 === 0) return Number(limits[field] !== undefined)");
        module.line("    if (selector % 3 === 1) return Number(usage[usageFields[index]!])");
        module.line("    return Number(limits[field])");
        module.line("  })");
        module.line(&format!("  return {order}[result - 1]"));
        module.line("}");
        module.line("");
    }
}

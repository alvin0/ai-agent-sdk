//! The input projection and its matching widths are computed in js_glue.
use super::Module;

pub(super) fn emit(m: &mut Module) {
    m.line("export const modelBatchSize = 32");
    m.line("export type ModelStage = 'process' | 'final' | 'forcedFinal'");
}

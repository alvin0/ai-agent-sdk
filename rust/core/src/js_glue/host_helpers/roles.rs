//! Opt-in managed agent role presets: hosts name the tools whose whole behavior is read-only.

use super::super::{Js, JsResult};

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}

/// `managedAgentRolePresets(options)`: explorer, worker and reviewer, all frozen.
pub(super) fn presets<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let listed = js.get_static(options, "readOnlyTools")?;
    let listed = if js.nullish(&listed) { js.array(&[])? } else { listed };
    let tools = freeze(js, js.call_static(&js.global_value("Array")?, "from", &[listed])?)?;
    let explorer = js.record_static(&[
        ("name", js.string("explorer")),
        (
            "description",
            js.string("Read-only investigation and evidence gathering."),
        ),
        (
            "whenToUse",
            js.string("An independent question can be answered without editing files."),
        ),
        (
            "instructions",
            js.string("Inspect and report evidence with file references. Do not modify the workspace."),
        ),
        ("tools", tools.clone()),
    ])?;
    let worker = js.record_static(&[
        ("name", js.string("worker")),
        (
            "description",
            js.string("Implement and verify a bounded task within its assigned write scope."),
        ),
        (
            "whenToUse",
            js.string("A concrete implementation can run in parallel with disjoint writes."),
        ),
    ])?;
    let reviewer = js.record_static(&[
        ("name", js.string("reviewer")),
        ("description", js.string("Read-only review with fresh context.")),
        (
            "whenToUse",
            js.string("An artifact exists and needs an independent correctness check."),
        ),
        (
            "instructions",
            js.string("Review independently. Report actionable findings with evidence; do not edit files."),
        ),
        ("tools", tools),
        ("context", js.string("fresh")),
    ])?;
    let roles = [freeze(js, explorer)?, freeze(js, worker)?, freeze(js, reviewer)?];
    freeze(js, js.array(&roles)?)
}

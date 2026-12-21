use super::super::{Module, Parameter, Signature, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[CatalogEntry]] from "./catalog-entries.ts");
    ts_link!(module, mixed [[skillRevision]] from "./catalog-revision.ts");
    ts_link!(module, mixed [[sameSkillResource]] from "./activation-policy.ts");
    emit_forward(
        module,
        Forward {
            name: "sameCatalogEntry",
            docs: &["Preserve activation when discovery describes the same definition and revision."],
            signature: Signature {
                params: vec![
                    Parameter::required("previous", named("CatalogEntry")),
                    Parameter::required("current", named("CatalogEntry")),
                ],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("skillRevision"),
            construct: false,
            arguments: &[
                Slot::Label("catalog"),
                Slot::Value("previous"),
                Slot::Value("current"),
                Slot::Value("sameSkillResource"),
            ],
            result: ResultMode::CastResult,
        },
    );
}

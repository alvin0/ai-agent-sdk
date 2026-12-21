use super::super::{Module, Parameter, Signature, Type, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ModelCallReport]] from "../../../observation/index.ts");
    ts_link!(module, type_only [[SupportSafeError], [UsageCoverageSummary]] from "../../../support-safe/error.ts");
    ts_link!(module, mixed [[deliveryData]] from "./data.ts");
    emit_forward(
        module,
        Forward {
            name: "supportSafeErrors",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("rawErrors", Type::Array(Box::new(named("unknown")), true)),
                    Parameter::required("calls", Type::Array(Box::new(named("ModelCallReport")), true)),
                    Parameter::required(
                        "options",
                        Type::Object(vec![
                            Member {
                                name: "usageCoverage",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: named("UsageCoverageSummary"),
                                docs: &[],
                            },
                            Member {
                                name: "possiblyBilled",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: named("number"),
                                docs: &[],
                            },
                            Member {
                                name: "limit",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: named("number"),
                                docs: &[],
                            },
                        ]),
                    ),
                ],
                generic: vec![],
                result: Type::Array(Box::new(named("SupportSafeError")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliveryData"),
            construct: false,
            arguments: &[
                Slot::Label("supportErrors"),
                Slot::Value("rawErrors"),
                Slot::Value("calls"),
                Slot::Value("options"),
            ],
            result: ResultMode::Return,
        },
    );
}

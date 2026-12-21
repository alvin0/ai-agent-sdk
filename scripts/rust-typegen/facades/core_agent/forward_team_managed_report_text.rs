use super::super::{Module, Parameter, Signature, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_const_forward};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[teamSurfacePolicy as policy]] from "./rust-surface.ts");
    emit_const_forward(
        module,
        Forward {
            name: "prefixWithinBytes",
            docs: &["Cut text to a byte budget without splitting a UTF-16 surrogate pair."],
            signature: Signature {
                params: vec![
                    Parameter::required("text", named("string")),
                    Parameter::required("maxBytes", named("number")),
                ],
                generic: vec![],
                result: named("string"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("policy"),
            construct: false,
            arguments: &[Slot::Label("reports.prefix"), Slot::Record(&["text", "maxBytes"])],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "truncate",
            docs: &["Keep both the initial findings and final verdict, including the marker in the cap."],
            signature: Signature {
                params: vec![
                    Parameter::required("text", named("string")),
                    Parameter::required("maxBytes", named("number")),
                ],
                generic: vec![],
                result: named("string"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("policy"),
            construct: false,
            arguments: &[Slot::Label("reports.truncate"), Slot::Record(&["text", "maxBytes"])],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "fitsReportBytes",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("text", named("string")),
                    Parameter::required("maxBytes", named("number")),
                ],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("policy"),
            construct: false,
            arguments: &[Slot::Label("reports.fits"), Slot::Record(&["text", "maxBytes"])],
            result: ResultMode::Return,
        },
    );
}

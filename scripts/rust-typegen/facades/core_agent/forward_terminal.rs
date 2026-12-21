use super::super::{Module, Parameter, Signature, Type, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[LegacyRunReport]] from "../report.ts");
    ts_link!(module, type_only [
        [RunReport], [RunTerminalRecord], [ToolSourceRunReference]
    ] from "../delivery-types.ts");
    ts_link!(module, mixed [[deliveryData]] from "./data.ts");
    emit_forward(
        module,
        Forward {
            name: "isPreparedTerminal",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("record", named("RunTerminalRecord"))],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliveryData"),
            construct: false,
            arguments: &[Slot::Label("isPrepared"), Slot::Value("record")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "preparedTerminalBytes",
            docs: &["Serialized UTF-8 size of a prepared record."],
            signature: Signature {
                params: vec![Parameter::required("record", named("RunTerminalRecord"))],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliveryData"),
            construct: false,
            arguments: &[Slot::Label("preparedBytes"), Slot::Value("record")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "createRunTerminalRecord",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required(
                        "report",
                        Type::Union(vec![named("LegacyRunReport"), named("RunReport")]),
                    ),
                    Parameter::optional("sources", Type::Array(Box::new(named("ToolSourceRunReference")), true)),
                ],
                generic: vec![],
                result: named("RunTerminalRecord"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliveryData"),
            construct: false,
            arguments: &[Slot::Label("terminal"), Slot::Value("report"), Slot::Value("sources")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "withTerminalDelivery",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("record", named("RunTerminalRecord")),
                    Parameter::required(
                        "delivery",
                        Type::Indexed(
                            Box::new(named("RunReport")),
                            Box::new(crate::render::literal("delivery")),
                        ),
                    ),
                ],
                generic: vec![],
                result: named("RunReport"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliveryData"),
            construct: false,
            arguments: &[
                Slot::Label("withDelivery"),
                Slot::Value("record"),
                Slot::Value("delivery"),
            ],
            result: ResultMode::Return,
        },
    );
}

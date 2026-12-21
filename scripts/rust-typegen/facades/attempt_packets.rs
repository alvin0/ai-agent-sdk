//! Ordered packet layouts for model observation. A source is an opaque
//! reference. Reading a live field again (including for presence) is observable.
use super::Module;

enum Field {
    Input(&'static str),
    Optional(&'static str),
    Slot(&'static str),
    Copy(&'static str),
    OptionalError,
    Origin,
    ReportId,
    ReportTiming,
}

enum Destination {
    Event(&'static str, &'static str),
    Report,
}

struct Layout {
    decoder: &'static str,
    target: Destination,
    fields: &'static [Field],
}

impl Layout {
    fn emit(&self, module: &mut Module) {
        let report = matches!(self.target, Destination::Report);
        let mut parameters = vec!["input: Fields"];
        match self.target {
            Destination::Event(_, _) => {
                parameters.extend(["host: EventHost", "eventId: string", "correlation: unknown"])
            }
            Destination::Report => {}
        }
        if self.fields.iter().any(|x| matches!(x, Field::Origin)) {
            parameters.push("row: AttemptRow");
        }
        if !matches!(self.target, Destination::Event(_, "point")) {
            parameters.push("at: string");
        }
        let mut slots = Vec::new();
        let mut fields = Vec::new();
        for field in self.fields {
            match field {
                Field::Input(key) => fields.push(format!("{key}: input['{key}']")),
                Field::Optional(key) => fields.push(format!(
                    "...(input['{key}'] === undefined ? {{}} : {{ {key}: input['{key}'] }})"
                )),
                Field::Slot(key) | Field::Copy(key) => {
                    let copy = matches!(field, Field::Copy(_));
                    slots.push(format!("{key}: {}", if copy { "object" } else { "unknown" }));
                    fields.push(if copy {
                        format!("{key}: {{ ...{key} }}")
                    } else {
                        key.to_string()
                    });
                }
                Field::OptionalError => {
                    slots.push("error: object | undefined".to_string());
                    let value = if report { "error" } else { "error: { ...error }" };
                    fields.push(format!("...(error === undefined ? {{}} : {{ {value} }})"));
                }
                Field::Origin => fields.push("origin: row.attemptInput['origin']".into()),
                Field::ReportId => fields.extend(
                    [
                        "attemptId: row.attemptId",
                        "spanId: row.attemptSpan.correlation.spanId",
                        "attemptNumber: row.attemptNumber",
                    ]
                    .map(str::to_owned),
                ),
                Field::ReportTiming => {
                    slots.extend(["durationMs: number".into(), "firstOutputMs: number | undefined".into()]);
                    fields.extend(
                        [
                            "startedAt: row.attemptStartedAt",
                            "endedAt: at",
                            "durationMs",
                            "...(firstOutputMs === undefined ? {} : { firstOutputMs })",
                        ]
                        .map(str::to_owned),
                    );
                }
            }
        }
        parameters.extend(slots.iter().map(String::as_str));
        module.line(&format!("function {}({}) {{", self.decoder, parameters.join(", ")));
        let data = fields.join(", ");
        match self.target {
            Destination::Report => module.line(&format!("  return deepFreeze({{ {data} }})")),
            Destination::Event(name, phase) => {
                let at = if phase == "point" {
                    "new Date().toISOString()"
                } else {
                    "at"
                };
                module.line("  return deepFreeze({ schemaVersion: 1, eventId, sequence: host.scope.nextSequence(),");
                module.line(&format!(
                    "    name: '{name}', phase: '{phase}', occurredAt: {at}, monotonicMs: host.scope.monotonicMs(),"
                ));
                module.line(&format!(
                    "    priority: 'critical', resource: host.input.resource, correlation, data: {{ {data} }} }})"
                ));
            }
        }
        module.line("}");
    }
}

pub(super) fn emit(module: &mut Module) {
    use Destination::{Event, Report};
    use Field::*;
    module.line("type Fields = Record<string, unknown>");
    module.line(
        "type EventHost = { scope: { nextSequence(): number; monotonicMs(): number }; input: { resource: unknown } }",
    );
    module.line("type AttemptRow = { attemptInput: Fields; attemptSpan: { correlation: { spanId: string } }; attemptId: string; attemptNumber: number; attemptStartedAt: string }");
    for layout in [
        Layout {
            decoder: "attemptStart",
            target: Event("sdk.provider.attempt", "start"),
            fields: &[
                Input("provider"),
                Input("model"),
                Slot("attemptNumber"),
                Input("method"),
                Input("origin"),
                Slot("dispatchState"),
            ],
        },
        Layout {
            decoder: "retryEvent",
            target: Event("sdk.provider.retry.scheduled", "point"),
            fields: &[Input("nextAttemptNumber"), Input("delayMs"), Input("failureCode")],
        },
        Layout {
            decoder: "attemptEnd",
            target: Event("sdk.provider.attempt", "end"),
            fields: &[
                Input("status"),
                Slot("durationMs"),
                Origin,
                Input("dispatchState"),
                Slot("coverage"),
                Copy("reported"),
                Optional("httpStatus"),
                Optional("providerRequestId"),
                OptionalError,
            ],
        },
        Layout {
            decoder: "attemptReport",
            target: Report,
            fields: &[
                ReportId,
                Input("status"),
                ReportTiming,
                Input("dispatchState"),
                Slot("coverage"),
                Slot("reported"),
                Origin,
                Optional("httpStatus"),
                Optional("providerRequestId"),
                OptionalError,
            ],
        },
    ] {
        layout.emit(module);
    }
}

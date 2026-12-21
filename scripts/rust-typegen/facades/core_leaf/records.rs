use super::super::{Module, named};

use super::super::{Parameter, Type, quote};
use super::forward::Slot;

pub(super) enum FrozenField {
    Slot(&'static str, Slot),
    Method {
        name: &'static str,
        params: Vec<Parameter>,
        result: Option<Type>,
        body: FrozenBody,
    },
}

pub(super) enum FrozenBody {
    Constant(Slot),
    Glue {
        accessor: &'static str,
        family: &'static str,
        slots: Vec<Slot>,
    },
}

pub(super) fn frozen(module: &mut Module, name: &str, ty: &str, entries: Vec<FrozenField>) {
    module.line(&format!("export const {name}: {ty} = Object.freeze({{"));
    for entry in entries {
        match entry {
            FrozenField::Slot(name, slot) => module.line(&format!("  {name}: {},", slot.render())),
            FrozenField::Method {
                name,
                params,
                result,
                body,
            } => {
                let params = super::forward::parameters(params, &[], module);
                let result = result.map(|ty| ty.render(&mut module.counts, 0, 0));
                let arrow = result
                    .as_ref()
                    .map_or_else(|| " => ".to_owned(), |ty| format!(": {ty} => "));
                let value = match body {
                    FrozenBody::Constant(slot) => slot.render(),
                    FrozenBody::Glue {
                        accessor,
                        family,
                        slots,
                    } => {
                        let args = slots.into_iter().map(Slot::render).collect::<Vec<_>>().join(", ");
                        let call = format!("{accessor}().coreJsGlue({}, [{args}])", quote(family));
                        result.map_or_else(|| call.clone(), |ty| format!("{call} as {ty}"))
                    }
                };
                module.line(&format!("  {name}: ({params}){arrow}{value},"));
            }
        }
    }
    module.line("})");
}

pub(super) fn closed_logger(module: &mut Module) {
    crate::contracts::logging::types::emit(module);
    let child = ("child", Slot::Ref("CLOSED_RUNTIME_LOGGER"));
    let levels = ["trace", "debug", "info", "warn", "error", "fatal"].map(|level| (level, Slot::Undefined));
    frozen(
        module,
        "CLOSED_RUNTIME_LOGGER",
        "SdkLogger",
        std::iter::once(child)
            .chain(levels)
            .map(|(name, slot)| FrozenField::Method {
                name,
                params: vec![],
                result: None,
                body: FrozenBody::Constant(slot),
            })
            .collect(),
    );
}

pub(super) fn null_prototype_record(module: &mut Module, name: &str, ty: Type) {
    let ty = ty.render(&mut module.counts, 0, 0);
    module.line(&format!("const {name}: {ty} = Object.create(null)"));
}

pub(super) fn support_safe(module: &mut Module) {
    use super::super::constants_shape::{self, Value};
    crate::contracts::support_safe::error::emit(module);
    use crate::render::RecordShape;
    let fields = crate::contracts::support_safe::error::UsageCoverageSummary::members()
        .into_iter()
        .map(|member| (member.name, Value::reference(0.to_string())))
        .collect();
    constants_shape::emit(
        module,
        true,
        "NOT_APPLICABLE_USAGE_COVERAGE",
        Some(named("UsageCoverageSummary")),
        Value::Record(fields).freeze(),
    );
}

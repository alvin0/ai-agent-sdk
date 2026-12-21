use super::super::{Docs, Generic, Module, Parameter, Signature, named, quote};
use crate::render::{Argument, Type, docs};

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Ref(&'static str),
    Text(&'static str),
    Undefined,
    Boolean(bool),
    Offset(&'static str, u32),
    HostMethod(&'static str, &'static str),
    EmptyObject,
    Stringify(&'static str),
}

impl Slot {
    pub(super) fn render(self) -> String {
        match self {
            Self::Ref(name) => name.to_owned(),
            Self::Text(value) => quote(value),
            Self::Undefined => "undefined".to_owned(),
            Self::Boolean(value) => value.to_string(),
            Self::Offset(name, offset) => format!("{name} + {offset}"),
            Self::HostMethod(owner, name) => format!("() => {owner}.{name}()"),
            Self::Stringify(value) => format!("String({value})"),
            Self::EmptyObject => "{}".to_owned(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Call(&'static str),
    Glue(&'static str, &'static str),
    Binding(&'static str, &'static str),
    RuntimeHooks {
        accessor: &'static str,
        family: &'static str,
        hooks: &'static str,
        runtime_hook: &'static str,
        missing_sdk_glue: Option<&'static str>,
    },
    Identity,
    InstanceOf(&'static str),
    ValidateNumber {
        dispatcher: &'static str,
        operation: &'static str,
        value: &'static str,
        option: &'static str,
    },
    CallAsserted(&'static str),
}

pub(super) struct Forward {
    pub(super) name: &'static str,
    pub(super) params: Vec<Parameter>,
    pub(super) result: Type,
    pub(super) target: Target,
    pub(super) slots: Vec<Slot>,
    pub(super) generic: Vec<Generic>,
    pub(super) comments: Docs,
    pub(super) predicate: Option<&'static str>,
    pub(super) wrap: Option<&'static str>,
    pub(super) nullish: Option<Slot>,
    pub(super) defaults: Vec<(&'static str, Slot)>,
}

impl Forward {
    pub(super) fn new(
        name: &'static str,
        params: Vec<Parameter>,
        result: Type,
        target: Target,
        slots: Vec<Slot>,
    ) -> Self {
        Self {
            name,
            params,
            result,
            target,
            slots,
            generic: vec![],
            comments: &[],
            predicate: None,
            wrap: None,
            nullish: None,
            defaults: vec![],
        }
    }

    pub(super) fn emit(self, module: &mut Module) {
        let args = self.slots.into_iter().map(Slot::render).collect::<Vec<_>>().join(", ");
        let ty = self.result.render(&mut module.counts, 0, 0);
        let result = self
            .predicate
            .map_or_else(|| ty.clone(), |name| format!("{name} is {ty}"));
        let signature = Signature {
            params: self.params,
            generic: self.generic,
            result: self.result,
        };
        let generic = crate::render::facade_generics(&signature.generic, &mut module.counts);
        let params = parameters(signature.params, &self.defaults, module);
        if !self.comments.is_empty() {
            module.line(docs(self.comments, 0).trim_end());
        }
        module.line(&format!(
            "export function {}{generic}({params}): {result} {{",
            self.name
        ));
        let cast = if self.predicate.is_some() { "boolean" } else { &ty };
        let call = match self.target {
            Target::Binding(accessor, method) => format!("{accessor}().{method}({args})"),
            Target::Call(entry) => format!("{entry}({args})"),
            Target::Glue(accessor, family) => format!("{accessor}().coreJsGlue({}, [{args}]) as {cast}", quote(family)),
            Target::RuntimeHooks {
                accessor,
                family,
                hooks,
                runtime_hook,
                missing_sdk_glue,
            } => {
                module.line(&format!("  const runtime = {accessor}()"));
                let hooks = format!("{{ ...{hooks}, {runtime_hook}: runtime.{runtime_hook} }}");
                if let Some(message) = missing_sdk_glue {
                    module.line("  if (typeof runtime.sdkJsGlue !== 'function') {");
                    module.line(&format!("    throw new Error({})", quote(message)));
                    module.line("  }");
                    format!("runtime.sdkJsGlue({}, [{args}], {hooks}) as {cast}", quote(family))
                } else {
                    format!("runtime.coreJsGlue({}, [{args}, {hooks}]) as {cast}", quote(family))
                }
            }
            Target::CallAsserted(entry) => format!("{entry}({args}) as {cast}"),
            Target::InstanceOf(class) => format!("{args} instanceof {class}"),
            Target::ValidateNumber {
                dispatcher,
                operation,
                value,
                option,
            } => {
                module.line(&format!(
                    "  {dispatcher}({}, {{ {value}, {option}: Boolean({option}) }})",
                    quote(operation)
                ));
                value.to_owned()
            }
            Target::Identity => format!("{args} as {cast}"),
        };
        let value = self.wrap.map_or_else(|| call.clone(), |wrap| format!("{wrap}({call})"));
        let value = self
            .nullish
            .map_or(value.clone(), |fallback| format!("{value} ?? {}", fallback.render()));
        module.line(&format!("  return {value}"));
        module.line("}");
    }
}

pub(super) fn required(name: &'static str, ty: &'static str) -> Parameter {
    Parameter::required(name, named(ty))
}

pub(super) fn generic(name: &'static str, constraint: Option<&'static str>) -> Generic {
    Generic {
        name,
        constraint: constraint.map(named),
        default: None,
    }
}

pub(super) fn array(ty: &'static str, readonly: bool) -> Type {
    Type::Array(Box::new(named(ty)), readonly)
}

pub(super) fn callback(params: Vec<(&'static str, Type)>, result: Type) -> Type {
    Type::Callback(
        params
            .into_iter()
            .map(|(name, ty)| Argument {
                name,
                ty,
                rest: false,
                optional: false,
            })
            .collect(),
        Box::new(result),
    )
}

pub(super) fn parameters(params: Vec<Parameter>, defaults: &[(&str, Slot)], module: &mut Module) -> String {
    params
        .into_iter()
        .map(|param| {
            let default = defaults.iter().find(|(name, _)| *name == param.name);
            let signature = Signature::new(vec![param], named("void"));
            let rendered = signature.parameters(module);
            default.map_or(rendered.clone(), |(_, value)| {
                format!("{rendered} = {}", value.render())
            })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn union(types: &[&'static str]) -> Type {
    Type::Union(types.iter().map(|ty| named(ty)).collect())
}

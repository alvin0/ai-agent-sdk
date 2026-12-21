use super::super::{Module, quote};

use super::super::{Parameter, Signature, field, named};
use super::forward::Slot;

pub(super) enum Value {
    Name(&'static str),
    Field(&'static str, &'static str),
    TargetName,
    String(&'static str),
    Frozen(&'static str),
}

impl Value {
    fn render(&self) -> String {
        match self {
            Self::Name(name) => (*name).to_owned(),
            Self::Field(value, property) => format!("{value}.{property}"),
            Self::String(value) => quote(value),
            Self::Frozen(value) => format!("Object.freeze({value})"),
            Self::TargetName => "new.target.name".to_owned(),
        }
    }
}

pub(super) struct ErrorFields {
    pub(super) name: &'static str,
    pub(super) base: &'static str,
    pub(super) args: Vec<Parameter>,
    pub(super) options: &'static str,
    pub(super) parent_args: Vec<Slot>,
    pub(super) fields: Vec<(&'static str, &'static str, Value)>,
    pub(super) facts: Option<ErrorFacts>,
}

pub(super) struct ErrorFacts {
    pub(super) dispatcher: &'static str,
}

impl ErrorFields {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            base,
            mut args,
            options,
            parent_args,
            fields,
            facts,
        } = self;
        module.line(&format!("export class {name} extends {base} {{"));
        let members = fields
            .iter()
            .filter(|(name, _, _)| *name != "name")
            .map(|(name, ty, _)| field(name, named(ty), true, false, &[]))
            .collect::<Vec<_>>();
        let rendered = crate::render::render_members(&members, &mut module.counts, 1, false);
        module.line(rendered.trim_end());
        args.push(Parameter::optional("options", named(options)));
        let params = Signature::new(args, named("void")).parameters(module);
        module.line(&format!("  constructor({params}) {{"));
        if let Some(facts) = facts {
            let ErrorFacts { dispatcher } = facts;
            module.line(&format!("    const facts = {dispatcher}(message, code, options)"));
        }
        let parent_args = parent_args.into_iter().map(Slot::render).collect::<Vec<_>>().join(", ");
        module.line(&format!("    super({parent_args})"));
        for (key, _, value) in fields {
            module.line(&format!("    this.{key} = {}", value.render()));
        }
        module.line("  }");
        module.line("}");
    }
}

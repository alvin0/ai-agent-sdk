use super::super::{Docs, Module, Parameter, Signature, Type, docs, named, quote};

pub(super) struct AssignedField(pub &'static str, pub Type, pub bool);

pub(super) enum Factory {
    Function(&'static str),
    FunctionWithOwner(&'static str),
    FunctionWithOwnedParameter(&'static str, &'static str),
    ClassWithOwner(&'static str),
    CoreGlue(&'static str, &'static [&'static str]),
}

pub(super) enum Delegate {
    Getter(Type),
    Method {
        params: Vec<Parameter>,
        result: Option<Type>,
        returns: bool,
        comments: Docs,
        trailing_default: Option<&'static str>,
    },
}

impl Delegate {
    fn render(self, module: &mut Module, field: &str, name: &str) {
        match self {
            Self::Getter(ty) => {
                let ty = ty.render(&mut module.counts, 0, 0);
                module.line(&format!("  get {name}(): {ty} {{ return this.{field}.{name} }}"));
            }
            Self::Method {
                params,
                result,
                returns,
                comments,
                trailing_default,
            } => {
                let documentation = docs(comments, 1);
                if !documentation.is_empty() {
                    module.line(documentation.trim_end());
                }
                let annotation =
                    result.map_or_else(String::new, |ty| format!(": {}", ty.render(&mut module.counts, 0, 0)));
                let sig = Signature::new(params, named("void"));
                let mut params = sig.parameters(module);
                if let Some(default) = trailing_default {
                    params.push_str(" = ");
                    params.push_str(&quote(default));
                }
                let args = sig.arguments();
                let result = if returns { "return " } else { "" };
                module.line(&format!(
                    "  {name}({params}){annotation} {{ {result}this.{field}.{name}({args}) }}"
                ));
            }
        }
    }
}

pub(super) struct Restore {
    pub factory: &'static str,
    pub signature: Signature,
    pub initializer: Parameter,
}

impl Restore {
    fn emit(self, module: &mut Module, class: &str, binding: &str, binding_type: &str) {
        let args = self.signature.arguments();
        let signature = self.signature.render(module);
        let factory = self.factory;
        module.line(&format!(
            "  static fromSnapshot{signature} {{ return {factory}({args}, {class}.createRestoredHost) }}"
        ));
        let init = Signature::new(vec![self.initializer], named("void"));
        let params = init.parameters(module);
        let args = init.arguments();
        module.line(&format!(
            "  private static createRestoredHost({params}): {binding_type} {{ return new {class}({args}).{binding} }}"
        ));
    }
}

pub(super) struct DelegatedClass {
    pub name: &'static str,
    pub type_parameter: Option<&'static str>,
    pub implements: Option<&'static str>,
    pub comments: Docs,
    pub fields: Vec<AssignedField>,
    pub binding: &'static str,
    pub binding_type: Type,
    pub factory: Factory,
    pub initializer: Vec<Parameter>,
    pub restore: Option<Restore>,
    pub delegates: Vec<(&'static str, Delegate)>,
}

impl DelegatedClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            type_parameter,
            implements,
            comments,
            fields,
            binding,
            binding_type,
            factory,
            initializer,
            restore,
            delegates,
        } = self;
        let documentation = docs(comments, 0);
        if !documentation.is_empty() {
            module.line(documentation.trim_end());
        }
        let implements = implements.map_or_else(String::new, |name| format!(" implements {name}"));
        let generic = type_parameter.map_or_else(String::new, |param| format!("<{param}>"));
        module.line(&format!("export class {name}{generic}{implements} {{"));
        for AssignedField(name, ty, readonly) in fields {
            let ty = ty.render(&mut module.counts, 0, 0);
            let prefix = if readonly { "readonly " } else { "" };
            module.line(&format!("  {prefix}{name}!: {ty}"));
        }
        let binding_type = binding_type.render(&mut module.counts, 0, 0);
        module.line(&format!("  private readonly {binding}: {binding_type}"));
        let init = Signature::new(initializer, named("void"));
        let mut params = init.parameters(module);
        let args = init.arguments();
        let call = match factory {
            Factory::Function(function) => format!("{function}({args})"),
            Factory::FunctionWithOwner(function) => format!("{function}(this, {args})"),
            Factory::FunctionWithOwnedParameter(function, property) => {
                params.insert_str(0, "private readonly ");
                format!("{function}(this.{property}, this)")
            }
            Factory::ClassWithOwner(class) => format!("new {class}({args}, this)"),
            Factory::CoreGlue(family, hooks) => {
                let family = quote(family);
                let hooks = hooks.join(", ");
                format!("requireRustRuntime().coreJsGlue({family}, [{args}, {hooks}]) as typeof this.{binding}")
            }
        };
        module.line(&format!("  constructor({params}) {{ this.{binding} = {call} }}"));
        if let Some(restore) = restore {
            restore.emit(module, name, binding, &binding_type);
        }
        for (name, delegate) in delegates {
            delegate.render(module, binding, name);
        }
        module.line("}");
    }
}

pub(super) fn prototype_method(class: &str, method: &str) -> super::super::constants_shape::Value {
    super::super::constants_shape::Value::reference(format!("{class}.prototype.{method}"))
}

use super::super::{Generic, Module, Parameter, Signature, Type, named, quote};
use super::forward::Slot;

pub(super) struct Method {
    name: &'static str,
    operation: &'static str,
    signature: Signature,
    getter: bool,
    symbol: bool,
    defaults: Vec<(&'static str, Slot)>,
}

impl Method {
    pub(super) fn new(name: &'static str, params: Vec<Parameter>, result: Type) -> Self {
        Self {
            name,
            operation: name,
            signature: Signature::new(params, result),
            getter: false,
            symbol: false,
            defaults: vec![],
        }
    }

    pub(super) fn operation(mut self, operation: &'static str) -> Self {
        self.operation = operation;
        self
    }

    pub(super) fn symbol(mut self) -> Self {
        self.symbol = true;
        self
    }

    pub(super) fn defaulted(mut self, name: &'static str, value: Slot) -> Self {
        self.defaults.push((name, value));
        self
    }

    pub(super) fn getter(name: &'static str, result: Type) -> Self {
        let mut method = Self::new(name, vec![], result);
        method.getter = true;
        method
    }
}

pub(super) struct BoundClass {
    pub(super) name: &'static str,
    pub(super) generic: Vec<Generic>,
    pub(super) constructor: Option<Vec<Parameter>>,
    pub(super) readonly_param: Option<&'static str>,
    pub(super) constructor_defaults: Vec<(&'static str, Slot)>,
    pub(super) binding: Type,
    pub(super) operation: &'static str,
    pub(super) slots: Vec<Slot>,
    pub(super) packet: bool,
    pub(super) interfaces: Vec<Type>,
    pub(super) fields: Vec<crate::render::Member>,
    pub(super) methods: Vec<Method>,
}

impl BoundClass {
    pub(super) fn emit(self, module: &mut Module) {
        self.render(module, false);
    }

    pub(super) fn bind_host(self, module: &mut Module) {
        self.render(module, true);
    }

    fn render(self, module: &mut Module, host:bool) {
        let generic = crate::render::facade_generics(&self.generic, &mut module.counts);
        let interfaces = self
            .interfaces
            .into_iter()
            .map(|ty| ty.render(&mut module.counts, 0, 0))
            .collect::<Vec<_>>()
            .join(", ");
        let implements = if interfaces.is_empty() {
            String::new()
        } else {
            format!(" implements {interfaces}")
        };
        module.line(&format!("export class {}{generic}{implements} {{", self.name));
        let fields = crate::render::render_members(&self.fields, &mut module.counts, 1, true);
        if !fields.is_empty() {
            module.line(fields.trim_end());
        }
        let ty = self.binding.render(&mut module.counts, 0, 0);
        let slots = self.slots.into_iter().map(Slot::render).collect::<Vec<_>>().join(", ");
        let init = if host {
            format!("{}({slots}) as {ty}", self.operation)
        } else {
            format!("requireRustRuntime().coreJsGlue({}, [{slots}]) as {ty}",quote(self.operation))
        };
        if let Some(params) = self.constructor {
            let params = super::forward::parameters(params, &self.constructor_defaults, module);
            let params = if self.readonly_param.is_some() {
                format!("readonly {params}")
            } else {
                params
            };
            module.line(&format!("  private readonly apply: {ty}"));
            module.line(&format!("  constructor({params}) {{"));
            module.line(&format!("    this.apply = {init}"));
            module.line("  }");
        } else {
            module.line(&format!("  private readonly apply = {init}"));
        }
        for method in self.methods {
            let args = method.signature.arguments();
            let operation = quote(method.operation);
            let packet = if args.is_empty() {
                operation
            } else if self.packet {
                format!("{operation}, [{args}]")
            } else {
                format!("{operation}, {args}")
            };
            let getter = if method.getter { "get " } else { "" };
            let discard = matches!(method.signature.result, Type::Name("void"));
            let generic = crate::render::facade_generics(&method.signature.generic, &mut module.counts);
            let result = method.signature.result.render(&mut module.counts, 0, 0);
            let params = super::forward::parameters(method.signature.params, &method.defaults, module);
            let name = if method.symbol {
                format!("[Symbol.{}]", method.name)
            } else {
                method.name.to_owned()
            };
            module.line(&format!("  {getter}{name}{generic}({params}): {result} {{"));
            let result = if discard { "" } else { "return " };
            module.line(&format!("    {result}this.apply({packet})"));
            module.line("  }");
        }
        module.line("}");
    }
}

pub(super) fn binding(fields: Vec<(&'static str, Type, bool)>) -> Type {
    use crate::render::{Argument, Syntax};
    Type::Syntax(Syntax::GenericCallback(
        vec![super::forward::generic("T", None)],
        fields
            .into_iter()
            .map(|(name, ty, optional)| Argument {
                name,
                ty,
                optional,
                rest: false,
            })
            .collect(),
        Box::new(named("T")),
    ))
}

pub(super) struct SyncBindingClass {
    pub(super) name: &'static str,
    pub(super) binding: &'static str,
    pub(super) parameter: Parameter,
    pub(super) initialize: &'static str,
    pub(super) default: Slot,
    pub(super) methods: Vec<Method>,
}

impl SyncBindingClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            binding,
            parameter,
            initialize,
            methods,
            default,
        } = self;
        module.line(&format!("export class {name} {{"));
        module.line(&format!(
            "  private readonly core = new (requireLeafBinding({}))()",
            quote(binding)
        ));
        let constructor = Signature::new(vec![parameter], named("void"));
        let params = constructor.parameters(module);
        let args = constructor.arguments();
        let default = default.render();
        module.line(&format!(
            "  constructor({params} = {default}) {{ this.{initialize}({args}) }}"
        ));
        for method in methods {
            let result = method.signature.result.render(&mut module.counts, 0, 0);
            let signature = method.signature.render(module);
            let args = method.signature.arguments();
            let operator = if method.getter { "get " } else { "" };
            let statement = if result == "void" { "" } else { "return " };
            let arguments = if args.is_empty() { "undefined" } else { &args };
            module.line(&format!("  {operator}{}{signature} {{", method.name));
            module.line(&format!(
                "    {statement}callSyncEffect<{result}>(this.core.apply.bind(this.core), {}, {arguments})",
                quote(method.operation),
            ));
            module.line("  }");
        }
        module.line("}");
    }
}

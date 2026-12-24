use super::super::{DefaultValue, Module, Type, docs, quote};
use crate::render::{Generic, facade_generics};

pub(super) struct Parameter {
    pub name: &'static str,
    ty: Type,
    optional: bool,
    rest: bool,
    default: Option<String>,
}

impl Parameter {
    pub(super) fn required(name: &'static str, ty: Type) -> Self {
        Self {
            name,
            ty,
            optional: false,
            rest: false,
            default: None,
        }
    }

    pub(super) fn optional(name: &'static str, ty: Type) -> Self {
        Self {
            optional: true,
            ..Self::required(name, ty)
        }
    }

    pub(super) fn rest(name: &'static str, ty: Type) -> Self {
        Self {
            rest: true,
            ..Self::required(name, ty)
        }
    }

    pub(super) fn defaulted(name: &'static str, ty: Type, value: DefaultValue) -> Self {
        let value = match value {
            DefaultValue::Integer(value) => value.to_string(),
            DefaultValue::Boolean(value) => value.to_string(),
            DefaultValue::EmptyObject => "{}".to_owned(),
            DefaultValue::Text(value) => super::super::quote(value),
            DefaultValue::Ref(name) => name.to_owned(),
        };
        Self {
            default: Some(value),
            ..Self::required(name, ty)
        }
    }

    fn render(&self, module: &mut Module, wrapper: bool) -> String {
        let rest = if self.rest { "..." } else { "" };
        let optional = if self.optional || !wrapper && self.default.is_some() {
            "?"
        } else {
            ""
        };
        let ty = self.ty.render(&mut module.counts, 0, 0);
        let default = self
            .default
            .as_ref()
            .filter(|_| wrapper)
            .map_or_else(String::new, |value| format!(" = {value}"));
        let annotation = if ty.is_empty() {
            String::new()
        } else {
            format!(": {ty}")
        };
        format!("{rest}{}{optional}{annotation}{default}", self.name)
    }
}

pub(super) struct Signature {
    pub generic: Vec<Generic>,
    pub params: Vec<Parameter>,
    pub result: Type,
}

impl Signature {
    pub(super) fn new(params: Vec<Parameter>, result: Type) -> Self {
        Self {
            generic: vec![],
            params,
            result,
        }
    }

    pub(super) fn render(&self, module: &mut Module) -> String {
        let generic = facade_generics(&self.generic, &mut module.counts);
        let parameters = self.parameters(module, true);
        let result = self.result.render(&mut module.counts, 0, 0);
        format!("{generic}({parameters}): {result}")
    }

    pub(super) fn parameters(&self, module: &mut Module, wrapper: bool) -> String {
        self.params
            .iter()
            .map(|param| param.render(module, wrapper))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn arguments(&self) -> String {
        self.params
            .iter()
            .map(|param| {
                let prefix = if param.rest { "..." } else { "" };
                format!("{prefix}{}", param.name)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Arguments to an existing Rust operation or host capability.
pub(super) enum Argument {
    Binding(&'static str),
    Text(&'static str),
    Boolean(bool),
    NullishUndefined(&'static str),
    Undefined,
}

impl Argument {
    pub(super) fn render(&self) -> String {
        match self {
            Self::Binding(name) => (*name).to_owned(),
            Self::Text(value) => quote(value),
            Self::Boolean(value) => value.to_string(),
            Self::NullishUndefined(value) => format!("{value} ?? undefined"),
            Self::Undefined => "undefined".into(),
        }
    }
}

pub(super) enum Packet {
    Array(Vec<Argument>),
    Record(Vec<(&'static str, Argument)>),
    Flat(Vec<Argument>),
}

impl Packet {
    fn render(&self) -> String {
        match self {
            Self::Array(args) => format!("[{}]", arguments(args)),
            Self::Flat(args) => arguments(args),
            Self::Record(fields) => {
                let fields = fields
                    .iter()
                    .map(|(key, value)| format!("{key}: {}", value.render()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{{ {fields} }}")
            }
        }
    }
}

fn arguments(args: &[Argument]) -> String {
    args.iter().map(Argument::render).collect::<Vec<_>>().join(", ")
}

pub(super) enum Capability {
    Binding(&'static str),
    Alias(&'static str, &'static str),
    Text(&'static str, &'static str),
    SpreadCall(&'static str),
    Member(&'static str, &'static str, &'static str),
    Getter(&'static str, &'static str, &'static str),
    MethodGetter(&'static str, &'static str, &'static str),
    PropertyGetter(&'static str, &'static str, &'static str),
    PropertyIs(&'static str, &'static str, &'static str, &'static str),
    EmptyRecord(&'static str),
    Record(&'static str, Vec<Capability>),
}

fn capabilities(fields: &[Capability]) -> String {
    let fields = fields
        .iter()
        .map(|field| match field {
            Capability::Binding(name) => (*name).to_owned(),
            Capability::Alias(key, binding) => format!("{key}: {binding}"),
            Capability::Text(key, value) => format!("{key}: {}", quote(value)),
            Capability::SpreadCall(name) => format!("...{name}()"),
            Capability::Member(key, object, member) => format!("{key}: {object}.{member}"),
            Capability::Getter(key, object, member) => format!("{key}: () => {object}.{member}"),
            Capability::MethodGetter(key, object, member) => format!("{key}: () => {object}.{member}()"),
            Capability::PropertyGetter(key, object, member) => format!("get {key}() {{ return {object}.{member} }}"),
            Capability::PropertyIs(key, object, member, value) => {
                format!("get {key}() {{ return {object}.{member} === {} }}", quote(value))
            }
            Capability::EmptyRecord(key) => format!("{key}: {{}}"),
            Capability::Record(key, fields) => format!("{key}: {}", capabilities(fields)),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{ {fields} }}")
}

pub(super) fn hooks(module: &mut Module, name: &str, fields: &[Capability]) {
    module.line(&format!("const {name} = {}", capabilities(fields)));
}

pub(super) enum Hooks {
    Named(&'static str),
    Inline(Vec<Capability>),
    Omit,
}

pub(super) struct Dispatch {
    pub entry: &'static str,
    pub operation: &'static str,
    pub packet: Packet,
    pub hooks: Hooks,
    pub tail: Vec<Argument>,
}

impl Dispatch {
    fn call(&self) -> String {
        let mut args = vec![quote(self.operation)];
        let packet = self.packet.render();
        if !packet.is_empty() {
            args.push(packet);
        }
        match &self.hooks {
            Hooks::Named(hooks) => args.push((*hooks).into()),
            Hooks::Inline(fields) => args.push(capabilities(fields)),
            Hooks::Omit => {}
        }
        args.extend(self.tail.iter().map(Argument::render));
        format!("{}({})", self.entry, args.join(", "))
    }
}

pub(super) enum ResultShape {
    Value,
    Cast,
    Discard,
    AwaitOptional,
    Optional,
}

pub(super) struct Forward {
    pub name: &'static str,
    pub comments: super::super::Docs,
    pub signature: Signature,
    pub exported: bool,
    pub asynchronous: bool,
    pub dispatch: Dispatch,
    pub result: ResultShape,
}

impl Forward {
    pub(super) fn emit(self, module: &mut Module) {
        let comments = docs(self.comments, 0);
        if !comments.is_empty() {
            module.line(comments.trim_end());
        }
        let exported = if self.exported { "export " } else { "" };
        let asynchronous = if self.asynchronous { "async " } else { "" };
        let signature = self.signature.render(module);
        let call = self.dispatch.call();
        let body = match self.result {
            ResultShape::Value => format!("return {call}"),
            ResultShape::Discard => call,
            ResultShape::Cast => {
                let ty = self.signature.result.render(&mut module.counts, 0, 0);
                format!("return {call} as {ty}")
            }
            ResultShape::Optional => {
                let ty = self.signature.result.render(&mut module.counts, 0, 0);
                format!("return ({call} as {ty} | null) ?? undefined")
            }
            ResultShape::AwaitOptional => {
                let ty = self.signature.result.render(&mut module.counts, 0, 0);
                format!("return (await {call} as Awaited<{ty}> | null) ?? undefined")
            }
        };
        module.line(&format!("{exported}{asynchronous}function {}{signature} {{", self.name));
        module.line(&format!("  {body}"));
        module.line("}");
    }
}

pub(super) fn default_parameter(name: &'static str, ty: Type, value: DefaultArgument) -> Parameter {
    Parameter {
        default: Some(value.render()),
        ..Parameter::required(name, ty)
    }
}

pub(super) enum DefaultArgument {
    Binding(&'static str),
    Member(&'static str, &'static str),
    Text(&'static str),
    EmptyArray,
}

impl DefaultArgument {
    fn render(&self) -> String {
        match self {
            Self::Binding(name) => (*name).to_owned(),
            Self::Member(object, member) => format!("{object}.{member}"),
            Self::Text(value) => quote(value),
            Self::EmptyArray => "[]".into(),
        }
    }
}

/// A constant whose value is supplied by a Rust operation.
pub(super) fn runtime_constant(module: &mut Module, name: &str, ty: Option<Type>, dispatch: Dispatch) {
    let annotation = ty.map_or_else(String::new, |ty| format!(": {}", ty.render(&mut module.counts, 0, 0)));
    module.line(&format!("export const {name}{annotation} = {}", dispatch.call()));
}

pub(super) fn alias(module: &mut Module, name: &str, binding: &str, comments: super::super::Docs) {
    let comments = docs(comments, 0);
    if !comments.is_empty() {
        module.line(comments.trim_end());
    }
    module.line(&format!("export const {name} = {binding}"));
}

pub(super) fn import_alias(module: &mut Module, type_only: bool, name: &str, alias: &str, path: &str) {
    let head = if type_only { "import type" } else { "import" };
    module.import(head, &[&format!("{name} as {alias}")], path);
}

/// Resolve a symbol-keyed capability without leaking the private bridge into the public API.
pub(super) fn symbol_lookup(module: &mut Module, owner: &str, symbol: &str, ty: &str, message: &str) {
    module.line(&format!("  const key = Symbol.for({})", quote(symbol)));
    module.line(&format!(
        "  const capability = ({owner} as unknown as Record<symbol, {ty} | undefined>)[key]"
    ));
    module.line(&format!("  if (!capability) throw new Error({})", quote(message)));
}

pub(super) struct SymbolDispatch {
    pub name: &'static str,
    pub owner: &'static str,
    pub symbol: &'static str,
    pub error: &'static str,
    pub signature: Signature,
}

impl SymbolDispatch {
    pub(super) fn emit(self, module: &mut Module) {
        let signature = self.signature.render(module);
        module.line(&format!("export function {}{signature} {{", self.name));
        let return_type = self.signature.result.render(&mut module.counts, 0, 0);
        let parameter_types = self.signature.parameters(module, false);
        module.line(&format!("  type Capability = ({parameter_types}) => {return_type}"));
        symbol_lookup(module, self.owner, self.symbol, "Capability", self.error);
        module.line(&format!("  return capability({})", self.signature.arguments()));
        module.line("}");
    }
}

pub(super) fn hooks_factory(module: &mut Module, name: &str, fields: &[Capability]) {
    module.line(&format!("const {name} = () => ({})", capabilities(fields)));
}

/// Apply an imported factory to a Rust-resolved option record. TypeScript infers
/// the original factory's return type for the public declaration.
pub(super) fn inferred_factory(
    module: &mut Module,
    name: &str,
    factory: &str,
    signature: &Signature,
    dispatch: Dispatch,
) {
    let parameters = signature.parameters(module, true);
    let input = signature.result.render(&mut module.counts, 0, 0);
    module.line(&format!("export function {name}({parameters}) {{"));
    module.line(&format!("  return {factory}({} as {input})", dispatch.call()));
    module.line("}");
}

use super::{Docs, Generic, Hook, Module, Signature, Type, docs, quote};

#[path = "core_composition_classes.rs"]
mod classes;
pub(super) use classes::*;

#[path = "core_composition_declarations.rs"]
mod declarations;
pub(super) use declarations::*;

#[path = "core_composition_adapters.rs"]
mod adapters;
pub(super) use adapters::*;

pub(super) enum Call {
    Forward(&'static str),
    Configure(&'static str, &'static str),
    Member(&'static str, &'static str),
    Project {
        entry: &'static str,
        slots: &'static [Slot],
        property: &'static str,
    },
    Packet {
        loader: &'static str,
        bind_runtime: bool,
        family: &'static str,
        slots: &'static [Slot],
    },
    Capture {
        entry: &'static str,
        operation: &'static str,
        hooks: Hooks,
    },
    Policy {
        entry: &'static str,
        operation: &'static str,
    },
    Glue {
        loader: &'static str,
        loaded: bool,
        family: &'static str,
        operation: Option<&'static str>,
        nested: bool,
        hooks: Option<Hooks>,
    },
}

pub(super) enum ArgumentDefault {
    Binding(&'static str),
    Factory(&'static str),
    EmptyArray,
}

impl ArgumentDefault {
    fn render(&self) -> String {
        match self {
            Self::Binding(name) => (*name).to_owned(),
            Self::Factory(name) => format!("{name}()"),
            Self::EmptyArray => "[]".to_owned(),
        }
    }
}

fn packet(args: &str, operation: Option<&str>, nested: bool, hooks: Option<Hooks>) -> String {
    let mut slots = Vec::new();
    slots.extend(operation.map(quote));
    if nested {
        slots.push(format!("[{args}]"));
    } else if !args.is_empty() {
        slots.push(args.to_owned());
    }
    slots.extend(hooks.map(Hooks::render));
    slots.join(", ")
}

impl Call {
    pub(super) fn render(self, args: &str, result: &str) -> String {
        match self {
            Self::Forward(entry) => format!("{entry}({args})"),
            Self::Configure(entry, options) => format!("{entry}({args}, {options})"),
            Self::Member(receiver, method) => format!("{receiver}.{method}({args})"),
            Self::Project { entry, slots, property } => {
                let args = slots.iter().map(Slot::render).collect::<Vec<_>>().join(", ");
                format!("{entry}({args}).{property}")
            }
            Self::Packet {
                loader,
                bind_runtime,
                family,
                slots,
            } => {
                let target = if bind_runtime {
                    "runtime".to_owned()
                } else {
                    format!("{loader}()")
                };
                let args = slots.iter().map(Slot::render).collect::<Vec<_>>().join(", ");
                format!("{target}.coreJsGlue({}, [{args}]) as {result}", quote(family))
            }
            Self::Capture {
                entry,
                operation,
                hooks,
            } => {
                format!("{entry}({}, {args}, {})", quote(operation), hooks.render())
            }
            Self::Policy { entry, operation } => format!("{entry}({}, [{args}])", quote(operation)),
            Self::Glue {
                loader,
                loaded,
                family,
                operation,
                nested,
                hooks,
            } => {
                let packet = packet(args, operation, nested, hooks);
                let access = if loaded { "" } else { "()" };
                let cast = if result.is_empty() {
                    String::new()
                } else {
                    format!(" as {result}")
                };
                format!("{loader}{access}.coreJsGlue({}, [{packet}]){cast}", quote(family))
            }
        }
    }

    pub(super) fn emit(self, module: &mut Module, name: &str, comments: Docs, signature: Signature) {
        self.emit_function(module, name, comments, signature, false);
    }

    pub(super) fn emit_function(
        self,
        module: &mut Module,
        name: &str,
        comments: Docs,
        signature: Signature,
        asynchronous: bool,
    ) {
        self.emit_defaults(module, name, comments, signature, asynchronous, &[]);
    }

    pub(super) fn emit_defaults(
        self,
        module: &mut Module,
        name: &str,
        comments: Docs,
        signature: Signature,
        asynchronous: bool,
        defaults: &[(&str, ArgumentDefault)],
    ) {
        if !comments.is_empty() {
            module.line(docs(comments, 0).trim_end());
        }
        let args = signature.arguments();
        let result = signature.result.render(&mut module.counts, 0, 0);
        let signature = if defaults.is_empty() {
            signature.render(module)
        } else {
            let generic = crate::render::facade_generics(&signature.generic, &mut module.counts);
            let parameters = signature
                .params
                .into_iter()
                .map(|parameter| {
                    let default = defaults.iter().find(|(name, _)| *name == parameter.name);
                    let parameter = Signature::new(vec![parameter], super::named("void")).parameters(module);
                    match default {
                        Some((_, default)) => format!("{parameter} = {}", default.render()),
                        None => parameter,
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{generic}({parameters}): {result}")
        };
        let prefix = if asynchronous { "async " } else { "" };
        module.line(&format!("export {prefix}function {name}{signature} {{"));
        if let Self::Packet {
            loader,
            bind_runtime: true,
            ..
        } = &self
        {
            module.line(&format!("  const runtime = {loader}()"));
        }
        module.line(&format!("  return {}", self.render(&args, &result)));
        module.line("}");
    }
}

pub(super) enum Slot {
    Value(&'static str),
    Resource(&'static str),
    Receiver(&'static str),
    Text(&'static str),
    Bool(bool),
    Array(&'static [Self]),
    Capabilities(&'static [HostHook]),
}

impl Slot {
    fn render(&self) -> String {
        match self {
            Self::Value(name) => (*name).to_owned(),
            Self::Resource(name) => format!("{name}()"),
            Self::Receiver(field) => format!("this.{field}"),
            Self::Text(value) => quote(value),
            Self::Bool(value) => value.to_string(),
            Self::Array(slots) => format!("[{}]", slots.iter().map(Self::render).collect::<Vec<_>>().join(", ")),
            Self::Capabilities(hooks) => Hooks::Inline(hooks).render(),
        }
    }
}

pub(super) fn frozen_view(
    module: &mut Module,
    name: &str,
    comments: Docs,
    signature: Signature,
    factory: &str,
    view: &str,
    bindings: &[(&str, &[&str])],
) {
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    let args = signature.arguments();
    let signature = signature.render(module);
    module.line(&format!("export async function {name}{signature} {{"));
    module.line(&format!("  const owner = await {factory}({args})"));
    module.line(&format!("  const facade: {view} = {{"));
    for (method, params) in bindings {
        let params = params.join(", ");
        module.line(&format!("    {method}: ({params}) => owner.{method}({params}),"));
    }
    module.line("  }");
    module.line("  return Object.freeze(facade)");
    module.line("}");
}

pub(super) enum HostHook {
    Link(Hook),
    Spread(&'static str),
    Resource(&'static str, &'static str),
    RuntimeBinding(&'static str, &'static str, &'static str),
    FrozenValues(&'static str, &'static str),
    Forward(
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
    ),
    Property(&'static str, &'static str, &'static str),
    AsyncGeneratorPrototype(&'static str),
}

pub(super) enum Hooks {
    Reference(&'static str),
    Inline(&'static [HostHook]),
}

impl Hooks {
    fn render(self) -> String {
        self.separated(", ")
    }

    fn separated(self, separator: &str) -> String {
        let fields = match self {
            Self::Reference(name) => return name.to_owned(),
            Self::Inline(fields) => fields,
        };
        let fields = fields
            .iter()
            .map(|field| match field {
                HostHook::Link(Hook::Alias(key, value)) => format!("{key}: {value}"),
                HostHook::Link(Hook::Value(key)) => (*key).to_owned(),
                HostHook::Link(Hook::Text(key, value)) => format!("{key}: {}", quote(value)),
                HostHook::Spread(value) => format!("...{value}"),
                HostHook::Resource(key, reader) => format!("{key}: {reader}()"),
                HostHook::RuntimeBinding(key, loader, binding) => format!("{key}: {loader}().{binding}"),
                HostHook::FrozenValues(key, table) => format!("{key}: Object.freeze(Object.values({table}))"),
                HostHook::Forward(key, function, params, args) => {
                    format!("{key}: ({}) => {function}({})", params.join(", "), args.join(", "))
                }
                HostHook::Property(key, value, property) => format!("{key}: {value}.{property}"),
                HostHook::AsyncGeneratorPrototype(key) => {
                    format!("{key}: Object.getPrototypeOf(Object.getPrototypeOf((async function* () {{}})()))")
                }
            })
            .collect::<Vec<_>>()
            .join(separator);
        format!("{{ {fields} }}")
    }
}

pub(super) fn multiline_hooks(module: &mut Module, name: &str, hooks: &'static [HostHook]) {
    let object = Hooks::Inline(hooks).separated(",\n  ");
    module.line(&format!("const {name} = {object}"));
}

pub(super) fn host_hooks(module: &mut Module, name: &str, hooks: &'static [HostHook]) {
    module.line(&format!("const {name} = {}", Hooks::Inline(hooks).render()));
}

pub(super) fn lazy_hooks(module: &mut Module, storage: &str, reader: &str, hooks: &'static [HostHook]) {
    let value = Hooks::Inline(hooks).render();
    module.line(&format!("const createHooks = () => ({value})"));
    module.line(&format!("let {storage}: ReturnType<typeof createHooks> | undefined"));
    module.line(&format!("function {reader}() {{ return {storage} ??= createHooks() }}"));
}

pub(super) fn namespace_import(module: &mut Module, name: &str, path: &str) {
    module.line(&format!("import * as {name} from {}", quote(path)));
}

pub(super) fn version(module: &mut Module, name: &str, value: u32) {
    module.line(&format!("export const {name} = {value} as const"));
}

pub(super) fn extend_frozen(module: &mut Module, name: &str, base: &str, key: &str, value: u32) {
    module.line(&format!(
        "export const {name} = Object.freeze({{ ...{base}, {key}: {value} }})"
    ));
}

pub(super) fn frozen_number_defaults(
    module: &mut Module,
    name: &str,
    entries: impl Iterator<Item = (&'static str, u32, bool)>,
) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for (key, value, widen) in entries {
        let annotation = if widen { " as number" } else { "" };
        module.line(&format!("  {key}: {value}{annotation},"));
    }
    module.line("})");
}

pub(super) fn frozen_strings(module: &mut Module, name: &str, entries: &[(&str, &str)], narrow: bool) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for (key, value) in entries {
        module.line(&format!("  {key}: {},", quote(value)));
    }
    module.line(if narrow { "} as const)" } else { "})" });
}

pub(super) fn abstract_subclass(module: &mut Module, exported: bool, name: &str, parent: &str) {
    let prefix = if exported { "export " } else { "" };
    module.line(&format!("{prefix}abstract class {name} extends {parent} {{}}"));
}

use std::{io, path::Path};

use crate::render::{Docs, Generic, Module, Type, docs, quote};

mod abstract_shape;
mod barrels;
mod class_shapes;
mod clock_effect;
mod companions;
mod constants_shape;
mod core_barrel;
mod core_host;
mod decision_shape;
mod embedding;
mod endpoint_shape;
mod module_shapes;
mod node;
mod openai;
mod openai_handles;
mod provider_bridge;
mod providers;
mod run_host;
mod runtime_shape;
mod sandbox_node;
mod stream;
mod stream_shape;
mod wire_hosts;
use class_shapes::{ErrorClass, Handle, HandleClass, HandleMethod};
use module_shapes::{
    Binding, Hook, emit_frozen_table, emit_hooks, export_frozen_strings, export_string, export_typed_string, field,
    hooks, link,
};
use stream_shape::Stream;

type Emitter = fn(&mut Module);
type Registry = &'static [(&'static str, Emitter)];

#[path = "facades/doc_overlay.rs"]
mod doc_overlay;

pub(super) fn write(directory: &Path, start: usize, manifest: &mut String) -> io::Result<()> {
    let outputs = [
        barrels::OUTPUTS,
        include!("facades/core_agent.rs"),
        {
            #[path = "facades/core_leaf.rs"]
            mod core_leaf;
            core_leaf::OUTPUTS
        },
        include!("facades/core_composition.rs"),
        core_host::OUTPUTS,
        run_host::OUTPUTS,
        companions::OUTPUTS,
        embedding::OUTPUTS,
        node::OUTPUTS,
        openai::OUTPUTS,
        openai_handles::OUTPUTS,
        providers::OUTPUTS,
        providers::c1c_facades::OUTPUTS,
        sandbox_node::OUTPUTS,
        stream::OUTPUTS,
        wire_hosts::OUTPUTS,
    ];
    let mut emitted = 0;
    for (index, (path, emit)) in (start..).zip(outputs.into_iter().flatten()) {
        let mut module = Module::default();
        emit(&mut module);
        if module.counts.escapes != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "runtime facade syntax exceptions are forbidden",
            ));
        }
        std::fs::write(
            directory.join(index.to_string()),
            doc_overlay::apply(path, module.finish()),
        )?;
        manifest.push_str(&format!("facade {path}\n"));
        emitted += 1;
    }
    println!("Runtime facade syntax exceptions: 0 across {emitted} modules");
    Ok(())
}

enum DefaultValue {
    Integer(u32),
    Boolean(bool),
    EmptyObject,
    Text(&'static str),
    Ref(&'static str),
}

struct Parameter {
    name: &'static str,
    ty: Type,
    optional: bool,
    rest: bool,
    default: Option<DefaultValue>,
}

impl Parameter {
    fn required(name: &'static str, ty: Type) -> Self {
        Self {
            name,
            ty,
            optional: false,
            rest: false,
            default: None,
        }
    }

    fn optional(name: &'static str, ty: Type) -> Self {
        Self {
            name,
            ty,
            optional: true,
            rest: false,
            default: None,
        }
    }

    fn rest(name: &'static str, ty: Type) -> Self {
        Self {
            name,
            ty,
            optional: false,
            rest: true,
            default: None,
        }
    }

    fn defaulted(name: &'static str, ty: Type, default: DefaultValue) -> Self {
        Self {
            name,
            ty,
            optional: false,
            rest: false,
            default: Some(default),
        }
    }
}

struct Signature {
    generic: Vec<Generic>,
    params: Vec<Parameter>,
    result: Type,
}

impl Signature {
    fn new(params: Vec<Parameter>, result: Type) -> Self {
        Self {
            generic: vec![],
            params,
            result,
        }
    }

    fn parameters(&self, module: &mut Module) -> String {
        self.params
            .iter()
            .map(|parameter| {
                let ty = parameter.ty.render(&mut module.counts, 0, 0);
                let rest = if parameter.rest { "..." } else { "" };
                let optional = if parameter.optional { "?" } else { "" };
                let default = match parameter.default {
                    None => String::new(),
                    Some(DefaultValue::Integer(value)) => format!(" = {value}"),
                    Some(DefaultValue::Boolean(value)) => format!(" = {value}"),
                    Some(DefaultValue::EmptyObject) => " = {}".to_owned(),
                    Some(DefaultValue::Text(value)) => format!(" = {}", quote(value)),
                    Some(DefaultValue::Ref(name)) => format!(" = {name}"),
                };
                let annotation = if ty.is_empty() {
                    String::new()
                } else {
                    format!(": {ty}")
                };
                format!("{rest}{}{optional}{annotation}{default}", parameter.name)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn render(&self, module: &mut Module) -> String {
        let generic = crate::render::facade_generics(&self.generic, &mut module.counts);
        let params = self.parameters(module);
        let result = self.result.render(&mut module.counts, 0, 0);
        format!("{generic}({params}): {result}")
    }

    fn arguments(&self) -> String {
        self.params
            .iter()
            .map(|param| {
                let rest = if param.rest { "..." } else { "" };
                format!("{rest}{}", param.name)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

enum PolicyPacket {
    Argument(&'static str),
    Number(&'static str),
    NumberList(&'static [&'static str]),
}

enum Body {
    Snapshot {
        entry: &'static str,
        operation: &'static str,
    },
    CoreGlue {
        family: &'static str,
        operation: &'static str,
        extra: &'static [&'static str],
        wrap: Option<&'static str>,
    },
    Lookup {
        table: &'static str,
        fresh_empty: bool,
    },
    DirectOperation {
        entry: &'static str,
        operation: &'static str,
    },
    AsyncGlue {
        entry: &'static str,
        operation: &'static str,
        hooks: &'static str,
    },
    Policy {
        operation: &'static str,
        packet: PolicyPacket,
    },
    CaptureLimits {
        operation: &'static str,
        model: &'static str,
        overrides: &'static str,
        callback: &'static str,
    },
    Construct(&'static str),
    ReceiverGlue {
        entry: &'static str,
        operation: &'static str,
    },
    Glue {
        entry: &'static str,
        operation: &'static str,
        hooks: &'static str,
    },
    Stream(Stream),
}

struct Function {
    name: &'static str,
    comments: Docs,
    overloads: Vec<Signature>,
    signature: Signature,
    body: Body,
}

impl Function {
    fn emit(self, module: &mut Module) {
        let Self {
            name,
            comments,
            overloads,
            signature,
            body,
        } = self;
        let comments = docs(comments, 0);
        if !comments.is_empty() {
            module.line(comments.trim_end());
        }
        for overload in overloads {
            let signature = overload.render(module);
            module.line(&format!("export function {name}{signature}"));
        }
        let args = signature.arguments();
        let result = signature.result.render(&mut module.counts, 0, 0);
        let signature = signature.render(module);
        if let Body::Stream(stream) = body {
            module.line(&format!("export async function* {name}{signature} {{"));
            stream.emit(module);
            module.line("}");
            return;
        }
        let prefix = if matches!(body, Body::AsyncGlue { .. }) {
            "async "
        } else {
            ""
        };
        let expression = match body {
            Body::CoreGlue {
                family,
                operation,
                extra,
                wrap,
            } => {
                let packet = [quote(operation), args]
                    .into_iter()
                    .chain(extra.iter().map(|extra| (*extra).to_owned()))
                    .collect::<Vec<_>>()
                    .join(", ");
                let call = format!(
                    "requireRustRuntime().coreJsGlue({}, [{packet}]) as {result}",
                    quote(family)
                );
                match wrap {
                    Some(wrap) => format!("return {wrap}({call})"),
                    None => format!("return {call}"),
                }
            }
            Body::Lookup { table, fresh_empty } => {
                let fallback = if fresh_empty { " ?? Object.freeze([])" } else { "" };
                format!("return {table}[{args}]{fallback}")
            }
            Body::Snapshot { entry, operation } => {
                format!("return {entry}({}, [captureOptions({args})], hooks)", quote(operation))
            }
            Body::DirectOperation { entry, operation } => format!("return {entry}({}, {args})", quote(operation)),
            Body::AsyncGlue {
                entry,
                operation,
                hooks,
            }
            | Body::Glue {
                entry,
                operation,
                hooks,
            } => format!("return {entry}({}, [{args}], {hooks})", quote(operation)),
            Body::Construct(class) => format!("return new {class}({args})"),
            Body::ReceiverGlue { entry, operation } => {
                format!("return {entry}({}, undefined, [{args}])", quote(operation))
            }
            Body::Policy { operation, packet } => match packet {
                PolicyPacket::Argument(value) => format!("return leafPolicy({}, {value})", quote(operation)),
                PolicyPacket::NumberList(values) => {
                    let packet = values
                        .iter()
                        .map(|value| format!("numberFact({value})"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("return leafPolicy({}, [{packet}])", quote(operation))
                }
                PolicyPacket::Number(value) => {
                    format!("return Number(leafPolicy({}, numberFact({value})))", quote(operation))
                }
            },
            Body::CaptureLimits {
                operation,
                model,
                overrides,
                callback,
            } => {
                let callback_key = quote(callback);
                let operation = quote(operation);
                format!(
                    "return resolveNumericCapabilities({operation}, {model}, {overrides}, {callback_key}, {callback})"
                )
            }
            Body::Stream(_) => return,
        };
        module.line(&format!("export {prefix}function {name}{signature} {{"));
        module.line(&format!("  {expression}"));
        module.line("}");
    }
}

fn named(name: &'static str) -> Type {
    Type::Name(name)
}

fn applied(name: &'static str, args: Vec<Type>) -> Type {
    Type::Apply(name, args)
}

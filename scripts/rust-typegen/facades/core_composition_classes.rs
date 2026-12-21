use super::{Call, Docs, Module, Signature, Type, docs, packet, quote};
use crate::render::{Member, render_members};

pub(in crate::facades) enum Initializer {
    Receiver(Call),
    Return(Call),
    Stored {
        field: &'static str,
        ty: Type,
    },
    Bind {
        field: &'static str,
        ty: Type,
        call: Call,
    },
}

pub(in crate::facades) enum MethodCall {
    CallableField(&'static str),
    Operation(Call),
    Forward {
        field: &'static str,
        method: &'static str,
    },
    Dispatch {
        field: &'static str,
        operation: &'static str,
    },
    State {
        field: &'static str,
        loader: &'static str,
        family: &'static str,
        operation: &'static str,
        packing: StatePacket,
    },
}

pub(in crate::facades) enum StatePacket {
    Array,
    Direct(usize),
}

pub(in crate::facades) struct Method {
    pub name: &'static str,
    pub signature: Signature,
    pub call: MethodCall,
    pub comments: Docs,
    pub getter: bool,
    pub returns: bool,
}

pub(in crate::facades) struct Class {
    pub name: &'static str,
    pub exported: bool,
    pub parent: Option<&'static str>,
    pub contract: Option<&'static str>,
    pub comments: Docs,
    pub fields: Vec<Member>,
    pub signature: Signature,
    pub parameter_properties: &'static [&'static str],
    pub load: Option<&'static str>,
    pub initializer: Initializer,
    pub methods: Vec<Method>,
}

impl Class {
    pub(in crate::facades) fn emit(self, module: &mut Module) {
        if !self.comments.is_empty() {
            module.line(docs(self.comments, 0).trim_end());
        }
        let prefix = if self.exported { "export " } else { "" };
        let parent = self.parent.map_or_else(String::new, |name| format!(" extends {name}"));
        let contract = self
            .contract
            .map_or_else(String::new, |name| format!(" implements {name}"));
        module.line(&format!("{prefix}class {}{parent}{contract} {{", self.name));
        let fields = render_members(&self.fields, &mut module.counts, 1, true);
        if !fields.is_empty() {
            module.line(fields.trim_end());
        }
        let bound_type = match &self.initializer {
            Initializer::Bind { field, ty, .. } | Initializer::Stored { field, ty } => {
                let ty = ty.render(&mut module.counts, 1, 0);
                module.line(&format!("  private readonly {field}: {ty}"));
                ty
            }
            _ => String::new(),
        };
        let args = self.signature.arguments();
        let parameters = self
            .signature
            .params
            .into_iter()
            .map(|param| {
                let visibility = if self.parameter_properties.contains(&param.name) {
                    "readonly "
                } else {
                    ""
                };
                let signature = Signature::new(vec![param], crate::facades::named("void"));
                format!("{visibility}{}", signature.parameters(module))
            })
            .collect::<Vec<_>>()
            .join(", ");
        module.line(&format!("  constructor({parameters}) {{"));
        if let Some(load) = self.load {
            module.line(&format!("    const runtime = {load}()"));
        }
        if self.parent.is_some() {
            module.line("    super()");
        }
        let expression = match self.initializer {
            Initializer::Receiver(call) => {
                let args = if args.is_empty() {
                    "this".to_owned()
                } else {
                    format!("this, {args}")
                };
                call.render(&args, "")
            }
            Initializer::Return(call) => format!("return {}", call.render(&args, self.name)),
            Initializer::Stored { field, .. } => format!("this.{field} = {field}"),
            Initializer::Bind { field, call, .. } => format!("this.{field} = {}", call.render(&args, &bound_type)),
        };
        module.line(&format!("    {expression}"));
        module.line("  }");
        for method in self.methods {
            if !method.comments.is_empty() {
                module.line(docs(method.comments, 1).trim_end());
            }
            let args = method.signature.arguments();
            let signature = method.signature.render(module);
            let getter = if method.getter { "get " } else { "" };
            module.line(&format!("  {getter}{}{signature} {{", method.name));
            let call = match method.call {
                MethodCall::CallableField(field) => format!("this.{field}({args})"),
                MethodCall::Operation(call) => {
                    let result = method.signature.result.render(&mut module.counts, 1, 0);
                    call.render(&args, &result)
                }
                MethodCall::Forward { field, method } => format!("this.{field}.{method}({args})"),
                MethodCall::Dispatch { field, operation } => {
                    let packet = packet(&args, Some(operation), false, None);
                    format!("this.{field}({packet})")
                }
                MethodCall::State {
                    field,
                    loader,
                    family,
                    operation,
                    packing,
                } => {
                    module.line(&format!("    const state = this.{field}"));
                    let result = method.signature.result.render(&mut module.counts, 1, 0);
                    let args = match packing {
                        StatePacket::Array => format!("[{args}]"),
                        StatePacket::Direct(width) => method
                            .signature
                            .params
                            .iter()
                            .map(|parameter| parameter.name)
                            .chain(std::iter::repeat("undefined"))
                            .take(width)
                            .collect::<Vec<_>>()
                            .join(", "),
                    };
                    format!(
                        "{loader}().coreJsGlue({}, [{}, state, {args}]) as {result}",
                        quote(family),
                        quote(operation)
                    )
                }
            };
            let returns = if method.returns { "return " } else { "" };
            module.line(&format!("    {returns}{call}"));
            module.line("  }");
        }
        module.line("}");
    }
}

use super::{Module, Signature, docs, quote};
use crate::render::Docs;

pub(super) enum Argument {
    Receiver,
    Name(&'static str),
    Element(&'static str, u8),
    Hooks(&'static [&'static str]),
}

pub(super) enum MethodBody {
    Abstract,
    Undefined,
    ResolvedEmptyList {
        require: &'static str,
    },
    Forward(&'static str),
    Glue {
        entry: &'static str,
        operation: &'static str,
        args: Vec<Argument>,
    },
    Binding {
        family: &'static str,
        operation: &'static str,
        args: Vec<Argument>,
    },
}

pub(super) struct Method {
    pub(super) name: &'static str,
    pub(super) signature: Signature,
    pub(super) comments: Docs,
    pub(super) body: MethodBody,
}

pub(super) fn emit(module: &mut Module, name: &str, methods: Vec<Method>) {
    emit_documented(module, &[], name, methods);
}

pub(super) fn emit_documented(module: &mut Module, comments: Docs, name: &str, methods: Vec<Method>) {
    let comments = docs(comments, 0);
    if !comments.is_empty() {
        module.line(comments.trim_end());
    }
    module.line(&format!("export abstract class {name} {{"));
    for Method {
        name,
        signature,
        comments,
        body,
    } in methods
    {
        let args = signature.arguments();
        let result = signature.result.render(&mut module.counts, 0, 0);
        let signature = signature.render(module);
        if !comments.is_empty() {
            module.line(docs(comments, 1).trim_end());
        }
        if matches!(body, MethodBody::Abstract) {
            module.line(&format!("  abstract {name}{signature}"));
            continue;
        }
        let value = match body {
            MethodBody::Abstract => continue,
            MethodBody::Undefined => "undefined".to_owned(),
            MethodBody::ResolvedEmptyList { require } => {
                module.line(&format!("  {name}{signature} {{"));
                module.line(&format!("    {require}()"));
                module.line("    return Promise.resolve([])");
                module.line("  }");
                continue;
            }
            MethodBody::Forward(entry) => format!("{entry}({args})"),
            MethodBody::Glue { entry, operation, args } => {
                let args = std::iter::once(quote(operation))
                    .chain(args.iter().map(argument))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{entry}({args})")
            }
            MethodBody::Binding {
                family,
                operation,
                args,
            } => {
                let args = std::iter::once(quote(operation))
                    .chain(args.iter().map(argument))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "requireRustRuntime().coreJsGlue({}, [{args}]) as {result}",
                    quote(family)
                )
            }
        };
        module.line(&format!("  {name}{signature} {{"));
        module.line(&format!("    return {value}"));
        module.line("  }");
    }
    module.line("}");
}

fn argument(arg: &Argument) -> String {
    match arg {
        Argument::Receiver => "this".to_owned(),
        Argument::Name(name) => (*name).to_owned(),
        Argument::Element(name, index) => format!("{name}[{index}]"),
        Argument::Hooks(hooks) => format!("{{ {} }}", hooks.join(", ")),
    }
}

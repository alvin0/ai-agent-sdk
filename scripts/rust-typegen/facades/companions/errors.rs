use crate::facades::{Module, quote};

pub(super) fn message_error(module: &mut Module, name: &str, default: Option<&str>) {
    let message = default.map_or_else(
        || "message: string".to_owned(),
        |default| format!("message = {}", quote(default)),
    );
    module.line(&format!("export class {name} extends Error {{"));
    module.line(&format!("  constructor({message}) {{"));
    module.line("    super(message)");
    module.line(&format!("    this.name = {}", quote(name)));
    module.line("  }");
    module.line("}");
    module.line("");
}

pub(super) fn reported_error(module: &mut Module, name: &str, report: &str, entry: &str, operation: &str) {
    module.line(&format!("export class {name} extends Error {{"));
    module.line(&format!("  readonly report: {report}"));
    module.line(&format!("  constructor(report: {report}) {{"));
    module.line(&format!("    super({entry}<string>({}, report))", quote(operation)));
    module.line(&format!("    this.name = {}", quote(name)));
    module.line("    this.report = report");
    module.line("  }");
    module.line("}");
    module.line("");
}

pub(super) fn named_error(module: &mut Module, name: &str, classes: &[&str]) {
    module.line(&format!(
        "export function {name}(error: {{ name: string; message: string }}): Error {{"
    ));
    for class in classes {
        module.line(&format!(
            "  if (error.name === {}) return new {class}(error.message)",
            quote(class)
        ));
    }
    module.line("  return new Error(error.message)");
    module.line("}");
    module.line("");
}

use crate::facades::{Docs, Parameter, docs};
use crate::render::Type;

pub(super) struct ErrorParameter {
    pub(super) param: Parameter,
    pub(super) property: bool,
    pub(super) empty_array: bool,
}

pub(super) enum Message<'a> {
    Argument(&'a str),
    Operation { entry: &'a str, name: &'a str },
}

pub(super) struct CodedError<'a> {
    pub(super) name: &'a str,
    pub(super) code: &'a str,
    pub(super) comments: Docs,
    pub(super) message: Message<'a>,
    pub(super) params: Vec<ErrorParameter>,
    pub(super) frozen_array: Option<(&'a str, Type, Docs)>,
}

impl CodedError<'_> {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            code,
            comments,
            message,
            params,
            frozen_array,
        } = self;
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export class {name} extends Error {{"));
        module.line(&format!("  readonly code = {} as const", quote(code)));
        if let Some((field, ty, docs)) = frozen_array.as_ref() {
            module.line(crate::render::docs(docs, 1).trim_end());
            let ty = ty.render(&mut module.counts, 1, 0);
            module.line(&format!("  readonly {field}: {ty}"));
        }
        let arguments = params
            .iter()
            .map(|param| param.param.name)
            .collect::<Vec<_>>()
            .join(", ");
        let params = params
            .into_iter()
            .map(|param| {
                let name = param.param.name;
                let ty = param.param.ty.render(&mut module.counts, 1, 0);
                let prefix = if param.property { "readonly " } else { "" };
                let optional = if param.param.optional { "?" } else { "" };
                let initial = if param.empty_array { " = []" } else { "" };
                format!("{prefix}{name}{optional}: {ty}{initial}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let message = match message {
            Message::Argument(value) => value.to_owned(),
            Message::Operation { entry, name } => format!("{entry}<string>({}, {arguments})", quote(name)),
        };
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!("    super({message})"));
        module.line(&format!("    this.name = {}", quote(name)));
        if let Some((field, _, _)) = frozen_array {
            module.line(&format!("    this.{field} = Object.freeze([...{field}])"));
        }
        module.line("  }");
        module.line("}");
        module.line("");
    }
}

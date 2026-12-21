use super::{Docs, Module, Parameter, Signature, Type, docs, named, quote};
use crate::render::Member;

pub(super) struct ErrorClass {
    pub(super) name: &'static str,
    pub(super) parent: &'static str,
    pub(super) options: &'static str,
    pub(super) failure: &'static str,
    pub(super) validation: &'static str,
    pub(super) facts: Vec<(&'static str, &'static str)>,
    pub(super) properties: Vec<Member>,
    pub(super) comments: Docs,
}

impl ErrorClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            parent,
            options,
            failure,
            validation,
            facts,
            properties,
            comments,
        } = self;
        module.line("const facts = {");
        for (key, kind) in facts {
            module.line(&format!("  {key}: {},", quote(kind)));
        }
        module.line("} as const");
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export class {name} extends {parent} {{"));
        let fields = crate::render::render_members(&properties, &mut module.counts, 1, false);
        module.line(fields.trim_end());
        module.line(&format!(
            "  constructor(message: string, code: string, options?: {options}) {{"
        ));
        module.line(&format!(
            "    validateErrorFacts({}, message, code, options, facts)",
            quote(validation)
        ));
        module.line(&format!(
            "    const failure = new {failure}(message, code, options).failure"
        ));
        module.line("    super(message, code, options)");
        module.line(&format!("    this.name = {}", quote(name)));
        module.line("    this.failure = failure");
        module.line("    assignErrorFacts(this, options, facts)");
        module.line("  }");
        module.line("}");
    }
}

pub(super) enum Handle {
    Bound {
        field: &'static str,
        signature: Type,
        entry: &'static str,
        operation: &'static str,
        hook: &'static str,
    },
    Receiver {
        entry: &'static str,
        initializer: &'static str,
    },
}

pub(super) struct HandleMethod {
    pub(super) name: &'static str,
    pub(super) operation: &'static str,
    pub(super) signature: Signature,
}

pub(super) struct HandleClass {
    pub(super) name: &'static str,
    pub(super) parent: &'static str,
    pub(super) exported: bool,
    pub(super) params: Vec<Parameter>,
    pub(super) handle: Handle,
    pub(super) methods: Vec<HandleMethod>,
    pub(super) comments: Docs,
}

impl HandleClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            parent,
            exported,
            params,
            handle,
            methods,
            comments,
        } = self;
        if !comments.is_empty() {
            module.line(docs(comments, 0).trim_end());
        }
        let visibility = if exported { "export " } else { "" };
        module.line(&format!("{visibility}class {name} extends {parent} {{"));
        if let Handle::Bound { field, signature, .. } = &handle {
            let signature = signature.render(&mut module.counts, 0, 0);
            module.line(&format!("  readonly #{field}: {signature}"));
        }
        let constructor = Signature::new(params, named("void"));
        let params = constructor.parameters(module);
        let args = constructor.arguments();
        module.line(&format!("  constructor({params}) {{"));
        module.line("    super()");
        let initialize = match &handle {
            Handle::Bound {
                field,
                entry,
                operation,
                hook,
                ..
            } => {
                format!(
                    "this.#{field} = {entry}({}, [[{args}]], {{ {hook} }})",
                    quote(operation)
                )
            }
            Handle::Receiver { entry, initializer } => {
                format!("{entry}({}, this, [{args}])", quote(initializer))
            }
        };
        module.line(&format!("    {initialize}"));
        module.line("  }");
        for HandleMethod {
            name,
            operation,
            signature,
        } in methods
        {
            let args = signature.arguments();
            let signature = signature.render(module);
            module.line(&format!("  override {name}{signature} {{"));
            let operation = quote(operation);
            let call = match &handle {
                Handle::Bound { field, .. } => format!("this.#{field}({operation}, {args})"),
                Handle::Receiver { entry, .. } => format!("{entry}({operation}, this, [{args}])"),
            };
            module.line(&format!("    return {call}"));
            module.line("  }");
        }
        module.line("}");
    }
}

use super::super::{Docs, Module, Parameter, Signature, Type, docs, named, quote};

pub(super) enum HookSource {
    None,
    Table(&'static str),
}

pub(super) struct ReceiverField {
    pub name: &'static str,
    pub ty: Type,
    pub private: bool,
    pub readonly: bool,
    pub optional: bool,
}

pub(super) struct ReceiverMethod {
    pub name: &'static str,
    pub operation: &'static str,
    pub comments: Docs,
    pub signature: Signature,
    pub getter: bool,
    pub asynchronous: bool,
    pub returns: bool,
}

pub(super) enum PacketParameter {
    Rest { readonly: bool },
    Optional(&'static str),
}

pub(super) enum ReceiverDispatch {
    Direct(&'static str),
    Packet {
        entry: &'static str,
        family: &'static str,
        hooks: HookSource,
        operation_param: &'static str,
        parameter: PacketParameter,
    },
}

pub(super) struct ReceiverClass {
    pub name: &'static str,
    pub comments: Docs,
    pub implements: Option<&'static str>,
    pub fields: Vec<ReceiverField>,
    pub constructor: Vec<Parameter>,
    pub initializer: &'static str,
    pub dispatch: ReceiverDispatch,
    pub methods: Vec<ReceiverMethod>,
}

impl ReceiverClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            comments,
            implements,
            fields,
            constructor,
            initializer,
            dispatch,
            methods,
        } = self;
        let documentation = docs(comments, 0);
        if !documentation.is_empty() {
            module.line(documentation.trim_end());
        }
        let implements = implements.map_or_else(String::new, |name| format!(" implements {name}"));
        module.line(&format!("export class {name}{implements} {{"));
        for ReceiverField {
            name,
            ty,
            private,
            readonly,
            optional,
        } in fields
        {
            let private = if private { "private " } else { "" };
            let readonly = if readonly { "readonly " } else { "" };
            let ty = ty.render(&mut module.counts, 0, 0);
            let optional = if optional { "?" } else { "" };
            module.line(&format!("  declare {private}{readonly}{name}{optional}: {ty}"));
        }

        let init = Signature::new(constructor, named("void"));
        let params = init.parameters(module);
        let args = init.arguments();
        let call = dispatch.invoke(initializer, &args);
        module.line(&format!("  constructor({params}) {{ {call} }}"));

        dispatch.emit_invoker(module);
        for method in methods {
            method.emit(module, &dispatch);
        }
        module.line("}");
    }
}

impl ReceiverDispatch {
    fn emit_invoker(&self, module: &mut Module) {
        let Self::Packet {
            entry,
            family,
            hooks,
            operation_param,
            parameter,
        } = self
        else {
            return;
        };
        let hooks = match hooks {
            HookSource::None => String::new(),
            HookSource::Table(table) => format!(", {table}"),
        };
        let family = quote(family);
        let (parameter, forwarded) = match parameter {
            PacketParameter::Rest { readonly } => {
                let qualifier = if *readonly { "readonly " } else { "" };
                (format!("...args: {qualifier}unknown[]"), "...args")
            }
            PacketParameter::Optional(name) => (format!("{name}?: unknown"), *name),
        };
        module.line(&format!(
            "  private invoke<T>({operation_param}: string, {parameter}): T {{"
        ));
        module.line(&format!(
            "    return {entry}({family}, [{operation_param}, this, {forwarded}]{hooks})"
        ));
        module.line("  }");
    }

    fn invoke(&self, operation: &str, args: &str) -> String {
        let operation = quote(operation);
        let separator = if args.is_empty() { "" } else { ", " };
        match self {
            Self::Direct(entry) => format!("{entry}(this, {operation}{separator}{args})"),
            Self::Packet { .. } => format!("this.invoke({operation}{separator}{args})"),
        }
    }
}

pub(super) fn register_prototype_method(module: &mut Module, register: &str, class: &str, method: &str) {
    module.line(&format!("{register}({class}.prototype.{method})"));
}

impl ReceiverMethod {
    pub(super) fn same_name(name: &'static str, signature: Signature) -> Self {
        let returns = !matches!(signature.result, Type::Name("void"));
        Self {
            name,
            operation: name,
            comments: &[],
            signature,
            getter: false,
            asynchronous: false,
            returns,
        }
    }

    fn emit(self, module: &mut Module, dispatch: &ReceiverDispatch) {
        let Self {
            name,
            operation,
            comments,
            signature,
            getter,
            asynchronous,
            returns,
        } = self;
        let documentation = docs(comments, 1);
        if !documentation.is_empty() {
            module.line(documentation.trim_end());
        }
        let prefix = if getter {
            "get "
        } else if asynchronous {
            "async "
        } else {
            ""
        };
        let args = signature.arguments();
        let signature = signature.render(module);
        let call = dispatch.invoke(operation, &args);
        let result = if returns { "return " } else { "" };
        module.line(&format!("  {prefix}{name}{signature} {{ {result}{call} }}"));
    }
}

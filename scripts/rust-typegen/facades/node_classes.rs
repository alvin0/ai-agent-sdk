use super::super::{Docs, Module, Type, docs, quote};
use super::shapes::Signature;
use crate::render::{Member, render_members};

pub(super) enum MemberKind {
    Method,
    Procedure,
    Getter,
    Setter,
}

pub(super) struct Operation {
    pub name: &'static str,
    pub kind: MemberKind,
    pub action: &'static str,
    pub signature: Signature,
}

/// A host interface object that delegates operations through state owned by Rust.
pub(super) struct StateClass {
    pub name: &'static str,
    pub comments: Docs,
    pub interface: &'static str,
    pub properties: Vec<Member>,
    pub flags: &'static [(&'static str, bool)],
    pub state: Type,
    pub constructor: Signature,
    pub entry: &'static str,
    pub operation_family: &'static str,
    pub hooks: &'static str,
    pub methods: Vec<Operation>,
}

impl StateClass {
    pub(super) fn emit(self, module: &mut Module) {
        module.line(docs(self.comments, 0).trim_end());
        module.line(&format!("export class {} implements {} {{", self.name, self.interface));
        let properties = render_members(&self.properties, &mut module.counts, 1, false);
        module.line(properties.trim_end());
        for (name, flag) in self.flags {
            module.line(&format!("  readonly {name} = {flag}"));
        }
        let state = self.state.render(&mut module.counts, 1, 0);
        module.line(&format!("  private readonly state: {state}"));
        let args = self.constructor.arguments();
        let params = self.constructor.parameters(module, true);
        let family = quote(self.operation_family);
        let entry = self.entry;
        let hooks = self.hooks;
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!(
            "    this.state = {entry}({family}, ['init', this, {args}], {hooks})"
        ));
        module.line("  }");
        for method in self.methods {
            let name = method.name;
            let args = method.signature.arguments();
            let rest = if args.is_empty() {
                String::new()
            } else {
                format!(", {args}")
            };
            let action = quote(method.action);
            let invoke = format!("{entry}({family}, [{action}, this.state{rest}], {hooks})");
            let signature = method.signature.render(module);
            let (prefix, declaration, body) = match method.kind {
                MemberKind::Method => ("", signature, format!("return {invoke}")),
                MemberKind::Procedure => ("", signature, invoke),
                MemberKind::Getter => ("get ", signature, format!("return {invoke}")),
                MemberKind::Setter => (
                    "set ",
                    format!("({})", method.signature.parameters(module, true)),
                    invoke,
                ),
            };
            module.line(&format!("  {prefix}{name}{declaration} {{"));
            module.line(&format!("    {body}"));
            module.line("  }");
        }
        module.line("}");
    }
}

pub(super) struct BindingHandle {
    pub name: &'static str,
    pub field: &'static str,
    pub constructor: Signature,
    pub entry: &'static str,
    pub operation: &'static str,
    pub hooks: &'static str,
    pub methods: Vec<Operation>,
}

impl BindingHandle {
    pub(super) fn emit(self, module: &mut Module) {
        let name = self.name;
        let field = self.field;
        let params = self.constructor.parameters(module, true);
        let args = self.constructor.arguments();
        let operation = quote(self.operation);
        let entry = self.entry;
        let hooks = self.hooks;
        module.line(&format!("export class {name} {{"));
        module.line(&format!("  readonly #{field}: {name}"));
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!(
            "    this.#{field} = {entry}({operation}, [{args}], {hooks}) as {name}"
        ));
        module.line("  }");
        for method in self.methods {
            let signature = method.signature.render(module);
            let args = method.signature.arguments();
            let name = method.name;
            let member = method.action;
            module.line(&format!("  {name}{signature} {{"));
            module.line(&format!("    return this.#{field}.{member}({args})"));
            module.line("  }");
        }
        module.line("}");
    }
}

pub(super) struct NamedError {
    pub name: &'static str,
    pub signature: Signature,
    pub message: ErrorMessage,
    pub options: Option<&'static str>,
}

pub(super) enum ErrorMessage {
    Text(&'static str),
    WithPrefix(&'static str, &'static str),
}

impl NamedError {
    pub(super) fn emit(self, module: &mut Module) {
        let name = self.name;
        let params = self.signature.parameters(module, true);
        let message = match self.message {
            ErrorMessage::Text(message) => quote(message),
            ErrorMessage::WithPrefix(binding, suffix) => {
                let escaped = suffix.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${");
                format!("`${{{binding}}}{escaped}`")
            }
        };
        let options = self.options.map_or_else(String::new, |binding| format!(", {binding}"));
        module.line(&format!("export class {name} extends Error {{"));
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!("    super({message}{options})"));
        module.line(&format!("    this.name = {}", quote(name)));
        module.line("  }");
        module.line("}");
    }
}

pub(super) fn inert_host(module: &mut Module, name: &str, interface: &str, identity: &str, ignored: &[&str]) {
    module.line(&format!("export const {name}: {interface} = {{"));
    module.line(&format!("  {identity}: () => {name},"));
    for method in ignored {
        module.line(&format!("  {method}() {{}},"));
    }
    module.line("}");
}

/// Materialize a callable host handle backed by one policy operation. The
/// construction hook owns the public metadata attached to the callable.
pub(super) struct CallableHandle {
    pub name: &'static str,
    pub docs: Docs,
    pub signature: Signature,
    pub policy: &'static str,
    pub identifier_operation: &'static str,
    pub read_operation: &'static str,
    pub input_key: &'static str,
    pub environment: (&'static str, &'static str),
    pub error: (&'static str, &'static str),
    pub constructor: &'static str,
    pub metadata: &'static [&'static str],
}

impl CallableHandle {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            docs: comments,
            signature,
            policy,
            identifier_operation,
            read_operation,
            input_key,
            environment: (host, table),
            error: (class, code),
            constructor,
            metadata,
        } = self;
        let declaration = signature.render(module);
        let input = signature.arguments();
        let identifier_operation = quote(identifier_operation);
        let read_operation = quote(read_operation);
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export function {name}{declaration} {{"));
        let packet = format!("{{ {input_key}: {input} }}");
        module.line("  type ReadResult = { value: string } | { message: string }");
        module.line(&format!(
            "  const id = {policy}<string>({identifier_operation}, {packet})"
        ));
        module.line("  const read = () => {");
        module.line(&format!(
            "    const result = {policy}<ReadResult>({read_operation}, {packet},",
        ));
        module.line(&format!("      (_, key) => {host}.{table}[key as string])"));
        module.line(&format!(
            "    if ('message' in result) throw new {class}(result.message, {code})"
        ));
        module.line("    return result.value");
        module.line("  }");
        module.line(&format!("  const handle = {constructor}({{"));
        module.line("    id,");
        module.line("    resolve: ({ signal }) => {");
        module.line("      signal.throwIfAborted()");
        module.line("      return read()");
        module.line("    },");
        module.line("  })");
        module.line("  return Object.freeze(Object.assign(read, {");
        for key in metadata {
            module.line(&format!("    {key}: handle.{key},"));
        }
        module.line("  }))");
        module.line("}");
    }
}

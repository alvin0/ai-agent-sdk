use super::super::{Docs, Module, Signature, Type, docs, quote};

/// A frozen object whose methods ignore their input. One method returns the
/// object itself, so derived children stay inert.
pub(super) struct InertObject {
    pub name: &'static str,
    pub ty: Type,
    pub reflexive: &'static str,
    pub methods: &'static [&'static str],
}

impl InertObject {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            ty,
            reflexive,
            methods,
        } = self;
        let ty = ty.render(&mut module.counts, 0, 0);
        module.line(&format!("export const {name}: {ty} = Object.freeze({{"));
        module.line(&format!("  {reflexive}: () => {name},"));
        for method in methods {
            module.line(&format!("  {method}: () => undefined,"));
        }
        module.line("})");
    }
}

/// An error subclass that keeps one public constructor fact and derives its
/// message from that fact: `prefix + fact + suffix`.
pub(super) struct FactError {
    pub name: &'static str,
    pub parent: &'static str,
    pub fact: &'static str,
    pub ty: Type,
    pub prefix: &'static str,
    pub suffix: &'static str,
}

impl FactError {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            parent,
            fact,
            ty,
            prefix,
            suffix,
        } = self;
        let ty = ty.render(&mut module.counts, 0, 0);
        module.line(&format!("export class {name} extends {parent} {{"));
        module.line(&format!("  constructor(readonly {fact}: {ty}, code: string) {{"));
        module.line(&format!(
            "    super(`{}${{{fact}}}{}`, code)",
            template(prefix),
            template(suffix)
        ));
        module.line("  }");
        module.line("}");
    }
}

fn template(text: &str) -> String {
    text.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${")
}

pub(super) fn identity_set(module: &mut Module, name: &str, ty: Type) {
    let ty = ty.render(&mut module.counts, 0, 0);
    module.line(&format!("const {name} = new WeakSet<{ty}>()"));
}

pub(super) fn symbol_key(module: &mut Module, name: &str, key: &str) {
    module.line(&format!("const {name} = Symbol.for({})", quote(key)));
}

/// How an overriding method produces its value.
pub(super) enum Body {
    /// Forward every argument to the same-named member of the bound handle.
    Bound(&'static str),
    /// Return a fixed string.
    Text(&'static str),
    /// Forward every argument to a module function.
    Function(&'static str),
}

pub(super) struct Override {
    pub name: &'static str,
    pub signature: Signature,
    pub body: Body,
}

/// A host subclass whose behavior lives in a handle created by the runtime.
pub(super) struct BoundSubclass {
    pub name: &'static str,
    pub parent: &'static str,
    pub comments: Docs,
    /// The codec symbol binding and the identity it reports.
    pub codec: (&'static str, &'static str),
    pub display: &'static str,
    pub handle: (&'static str, Type),
    pub param: (&'static str, Type),
    /// Glue entry, operation, and hooks binding that create the handle.
    pub create: (&'static str, &'static str, &'static str),
    /// A handle member assigned to an optional host member when present.
    pub optional: (&'static str, &'static str),
    pub methods: Vec<Override>,
}

impl BoundSubclass {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            parent,
            comments,
            codec: (codec, id),
            display,
            handle: (field, handle),
            param: (param, param_type),
            create: (entry, operation, hooks),
            optional: (source, target),
            methods,
        } = self;
        if !comments.is_empty() {
            module.line(docs(comments, 0).trim_end());
        }
        let handle = handle.render(&mut module.counts, 0, 0);
        let param_type = param_type.render(&mut module.counts, 0, 0);
        module.line(&format!("class {name} extends {parent} {{"));
        module.line(&format!("  [{codec}]() {{ return {{ id: {} }} }}", quote(id)));
        module.line(&format!("  readonly #{field}: {handle}"));
        module.line(&format!("  protected readonly displayName = {}", quote(display)));
        module.line(&format!("  constructor({param}: {param_type}) {{"));
        module.line("    super()");
        module.line(&format!(
            "    this.#{field} = {entry}({}, [{param}], {hooks})",
            quote(operation)
        ));
        module.line(&format!(
            "    if (this.#{field}.{source} !== undefined) this.{target} = this.#{field}.{source}"
        ));
        module.line("  }");
        for Override { name, signature, body } in methods {
            let args = signature.arguments();
            let signature = signature.render(module);
            let value = match body {
                Body::Bound(member) => format!("this.#{field}.{member}({args})"),
                Body::Text(text) => quote(text),
                Body::Function(function) => format!("{function}({args})"),
            };
            module.line(&format!("  protected override {name}{signature} {{"));
            module.line(&format!("    return {value}"));
            module.line("  }");
        }
        module.line("}");
    }
}

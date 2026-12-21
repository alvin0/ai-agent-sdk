use super::super::{HandleMethod, Module, Parameter, Signature, named, quote};

pub(super) struct StateHandle {
    pub name: &'static str,
    pub base: &'static str,
    pub parameters: Vec<Parameter>,
    pub initialize: &'static str,
    pub entry: Dispatch,
    pub methods: Vec<HandleMethod>,
}

pub(super) enum Dispatch {
    Function(&'static str),
    Checked(Entry),
}

pub(super) struct Entry {
    pub accessor: &'static str,
    pub package_selector: &'static str,
    pub selector_arg: &'static str,
}

impl StateHandle {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            base,
            parameters,
            initialize,
            entry,
            methods,
        } = self;
        let signature = Signature::new(parameters, named("void"));
        let params = signature.parameters(module);
        let args = signature.arguments();
        module.line(&format!("class {name} extends {base} {{"));
        let dispatch = match &entry {
            Dispatch::Function(entry) => *entry,
            Dispatch::Checked(_) => {
                module.line("  readonly #dispatch");
                "this.#dispatch"
            }
        };
        module.line("  readonly #state: unknown");
        module.line(&format!("  constructor({params}) {{"));
        module.line("    super()");
        let receiver = if let Dispatch::Checked(Entry {
            accessor,
            package_selector,
            selector_arg,
        }) = entry
        {
            module.line(&format!(
                "    this.#dispatch = {accessor}({package_selector}({selector_arg}))"
            ));
            ", this"
        } else {
            ""
        };
        module.line(&format!(
            "    this.#state = {dispatch}({}, {args}{receiver})",
            quote(initialize)
        ));
        module.line("  }");
        for HandleMethod {
            name,
            operation,
            signature,
        } in methods
        {
            let args = signature.arguments();
            let signature = signature.render(module);
            let tail = if args.is_empty() {
                String::new()
            } else {
                format!(", {args}")
            };
            module.line(&format!("  override {name}{signature} {{"));
            module.line(&format!(
                "    return {dispatch}({}, this.#state{tail})",
                quote(operation)
            ));
            module.line("  }");
        }
        module.line("}");
    }
}

pub(super) struct SymbolFactory {
    pub installer: &'static str,
    pub constructor: &'static str,
    pub target: &'static str,
    pub symbol: &'static str,
    pub selector: &'static str,
    pub kinds: [&'static str; 2],
    pub packages: [&'static str; 2],
    pub options: &'static str,
    pub entry: &'static str,
    pub operation: &'static str,
}

impl SymbolFactory {
    pub fn emit(self, module: &mut Module) {
        let Self {
            installer,
            constructor,
            target,
            symbol,
            selector,
            kinds,
            packages,
            options,
            entry,
            operation,
        } = self;
        let [first_kind, second_kind] = kinds.map(quote);
        let [first_package, second_package] = packages.map(quote);
        module.line(&format!("type Kind = {first_kind} | {second_kind}"));
        module.line(&format!("function {selector}(kind: Kind): string {{"));
        module.line(&format!(
            "  return kind === {first_kind} ? {first_package} : {second_package}"
        ));
        module.line("}");
        module.line(&format!("export function {installer}() {{"));
        module.line(&format!(
            "  Object.defineProperty({target}, Symbol.for({}), {{",
            quote(symbol)
        ));
        module.line(&format!(
            "    value: (kind: Kind, options: {options}, hooks?: object) => hooks === undefined"
        ));
        module.line(&format!("      ? new {constructor}(kind, options)"));
        module.line(&format!(
            "      : {entry}({selector}(kind))({}, kind, options, hooks),",
            quote(operation)
        ));
        module.line("  })");
        module.line("}");
    }
}

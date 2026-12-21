use super::super::Module;

pub(super) enum TableForm {
    Record,
    Factory,
    Arrow,
}

pub(super) enum Capability {
    Binding(&'static str),
    Alias(&'static str, &'static str),
    Property(&'static str, &'static str, &'static str),
    Record(&'static str, Vec<Self>),
}

impl Capability {
    fn emit(self, module: &mut Module, depth: usize) {
        let indent = "  ".repeat(depth);
        match self {
            Self::Binding(key) => module.line(&format!("{indent}{key},")),
            Self::Alias(key, value) => module.line(&format!("{indent}{key}: {value},")),
            Self::Property(key, source, member) => module.line(&format!("{indent}{key}: {source}.{member},")),
            Self::Record(key, values) => {
                module.line(&format!("{indent}{key}: {{"));
                for value in values {
                    value.emit(module, depth + 1);
                }
                module.line(&format!("{indent}}},"));
            }
        }
    }
}

pub(super) fn emit(module: &mut Module, name: &str, exported: bool, form: TableForm, values: Vec<Capability>) {
    let visibility = if exported { "export " } else { "" };
    let depth = match form {
        TableForm::Record => {
            module.line(&format!("{visibility}const {name} = {{"));
            1
        }
        TableForm::Factory => {
            module.line(&format!("{visibility}function {name}() {{"));
            module.line("  return {");
            2
        }
        TableForm::Arrow => {
            module.line(&format!("{visibility}const {name} = () => ({{"));
            1
        }
    };
    for value in values {
        value.emit(module, depth);
    }
    match form {
        TableForm::Record => module.line("}"),
        TableForm::Factory => {
            module.line("  }");
            module.line("}");
        }
        TableForm::Arrow => module.line("})"),
    }
}

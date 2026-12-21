use super::{Module, Type, quote};

pub(super) enum Value {
    Text(&'static str),
    Number(u64),
    Reference(String),
    Array(Vec<Self>),
    Record(Vec<(&'static str, Self)>),
    Narrow(Box<Self>),
    Freeze(Box<Self>),
}

impl Value {
    pub(super) fn reference(name: impl Into<String>) -> Self {
        Self::Reference(name.into())
    }

    pub(super) fn narrow(self) -> Self {
        Self::Narrow(Box::new(self))
    }

    pub(super) fn freeze(self) -> Self {
        Self::Freeze(Box::new(self))
    }

    fn render(&self, depth: usize) -> String {
        match self {
            Self::Text(value) => quote(value),
            Self::Number(value) => value.to_string(),
            Self::Reference(value) => value.clone(),
            Self::Array(values) => {
                let values = values
                    .iter()
                    .map(|value| value.render(depth))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("[{values}]")
            }
            Self::Record(fields) => {
                let indent = "  ".repeat(depth);
                let fields = fields
                    .iter()
                    .map(|(key, value)| {
                        let value = value.render(depth + 1);
                        format!("{indent}  {}: {value},\n", quote(key))
                    })
                    .collect::<String>();
                format!("{{\n{fields}{indent}}}")
            }
            Self::Narrow(value) => format!("{} as const", value.render(depth)),
            Self::Freeze(value) => format!("Object.freeze({})", value.render(depth)),
        }
    }
}

pub(super) fn emit(module: &mut Module, exported: bool, name: &str, ty: Option<Type>, value: Value) {
    let visibility = if exported { "export " } else { "" };
    let annotation = ty.map_or_else(String::new, |ty| format!(": {}", ty.render(&mut module.counts, 0, 0)));
    module.line(&format!("{visibility}const {name}{annotation} = {}", value.render(0)));
}

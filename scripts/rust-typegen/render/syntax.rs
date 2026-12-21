use super::{Argument, Counts, Generic, Type, arguments, indentation};

pub enum MappedAccess {
    Readonly,
    Mutable,
}

pub enum Syntax {
    Group(Box<Type>),
    Tuple(Vec<Type>, bool),
    OptionalTupleElement(Box<Type>),
    TupleLabel(&'static str, Box<Type>),
    Constructor(Vec<Argument>, Box<Type>),
    GenericCallback(Vec<Generic>, Vec<Argument>, Box<Type>),
    Mapped {
        access: MappedAccess,
        key: &'static str,
        source: Box<Type>,
        value: Box<Type>,
    },
}

impl Syntax {
    pub(super) fn precedence(&self) -> u8 {
        match self {
            Self::Constructor(..) | Self::GenericCallback(..) => 1,
            _ => 5,
        }
    }

    pub(super) fn render(&self, counts: &mut Counts, depth: usize) -> String {
        match self {
            Self::Group(ty) => format!("({})", ty.render(counts, depth, 0)),
            Self::Tuple(items, readonly) => {
                let items = items
                    .iter()
                    .map(|item| item.render(counts, depth, 0))
                    .collect::<Vec<_>>()
                    .join(", ");
                let prefix = if *readonly { "readonly " } else { "" };
                format!("{prefix}[{items}]")
            }
            Self::OptionalTupleElement(ty) => format!("{}?", ty.render(counts, depth, 5)),
            Self::TupleLabel(label, ty) => format!("{label}: {}", ty.render(counts, depth, 0)),
            Self::Constructor(args, result) => {
                format!(
                    "new ({}) => {}",
                    arguments(args, counts, depth),
                    result.render(counts, depth, 0)
                )
            }
            Self::GenericCallback(params, args, result) => format!(
                "{}({}) => {}",
                generics(params, counts, depth),
                arguments(args, counts, depth),
                result.render(counts, depth, 0)
            ),
            Self::Mapped {
                access,
                key,
                source,
                value,
            } => {
                counts.members += 1;
                let access = match access {
                    MappedAccess::Readonly => "readonly",
                    MappedAccess::Mutable => "-readonly",
                };
                format!(
                    "{{\n{}{access} [{key} in {}]: {};\n{}}}",
                    indentation(depth + 1),
                    source.render(counts, depth + 1, 0),
                    value.render(counts, depth + 1, 0),
                    indentation(depth)
                )
            }
        }
    }
}

pub(super) fn generics(params: &[Generic], counts: &mut Counts, depth: usize) -> String {
    if params.is_empty() {
        return String::new();
    }
    let params = params
        .iter()
        .map(|param| {
            let mut text = param.name.to_owned();
            if let Some(constraint) = &param.constraint {
                text.push_str(" extends ");
                text.push_str(&constraint.render(counts, depth, 0));
            }
            if let Some(default) = &param.default {
                text.push_str(" = ");
                text.push_str(&default.render(counts, depth, 0));
            }
            text
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("<{params}>")
}

pub(super) fn method(ty: &Type, counts: &mut Counts, depth: usize) -> Option<String> {
    let (params, args, result) = match ty {
        Type::Callback(args, result) => ([].as_slice(), args, result),
        Type::Syntax(Syntax::GenericCallback(params, args, result)) => {
            (params.as_slice(), args, result)
        }
        _ => return None,
    };
    Some(format!(
        "{}({}): {}",
        generics(params, counts, depth),
        arguments(args, counts, depth),
        result.render(counts, depth, 0)
    ))
}

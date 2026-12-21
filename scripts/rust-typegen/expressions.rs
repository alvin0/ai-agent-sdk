use super::{Argument, Counts, Docs, Type, arguments, docs, quote};

pub enum Expression {
    Parenthesized(Type),
    Tuple(Vec<Type>),
    ValueQuery(&'static str),
    TemplatePrefix(&'static str, Type),
    IndexSignature(&'static str, Type, Type),
    Constructor(Vec<Argument>, Type),
    Conditional(Type, Type, Type, Type),
    Infer(&'static str),
    ReadonlyMapped(&'static str, Type, Type),
    Documented(Docs, Type),
}

impl Expression {
    pub fn precedence(&self) -> u8 {
        match self {
            Self::Conditional(..) => 0,
            Self::Constructor(..) => 1,
            _ => 5,
        }
    }

    pub fn render(&self, counts: &mut Counts, depth: usize, parent: u8) -> String {
        match self {
            Self::Parenthesized(ty) => format!("({})", ty.render(counts, depth, 0)),
            Self::Tuple(elements) => {
                let elements = elements
                    .iter()
                    .map(|ty| ty.render(counts, depth, 0))
                    .collect::<Vec<_>>();
                format!("[{}]", elements.join(", "))
            }
            Self::ValueQuery(name) => format!("typeof {name}"),
            Self::TemplatePrefix(prefix, ty) => {
                let quoted = quote(prefix);
                let prefix = quoted
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
                    .unwrap_or(prefix);
                format!("`{prefix}${{{}}}`", ty.render(counts, depth, 0))
            }
            Self::IndexSignature(name, key, value) => {
                let key = key.render(counts, depth, 0);
                let value = value.render(counts, depth, 0);
                format!("[{name}: {key}]: {value}")
            }
            Self::Constructor(args, result) => {
                let args = arguments(args, counts, depth);
                let result = result.render(counts, depth, 0);
                format!("new ({args}) => {result}")
            }
            Self::Conditional(check, bound, yes, no) => {
                let check = check.render(counts, depth, 0);
                let bound = bound.render(counts, depth, 0);
                let yes = yes.render(counts, depth, 0);
                let no = no.render(counts, depth, 0);
                format!("{check} extends {bound} ? {yes} : {no}")
            }
            Self::Infer(name) => format!("infer {name}"),
            Self::ReadonlyMapped(name, keys, value) => {
                counts.members += 1;
                let keys = keys.render(counts, depth, 0);
                let value = value.render(counts, depth, 0);
                format!("{{ readonly [{name} in {keys}]: {value} }}")
            }
            Self::Documented(lines, ty) => {
                let comment = docs(lines, depth);
                let ty = ty.render(counts, depth, parent);
                format!("\n{comment}{}{ty}", super::indentation(depth))
            }
        }
    }
}

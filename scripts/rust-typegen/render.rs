use std::fmt::Write as _;

mod syntax;
pub use syntax::{MappedAccess, Syntax};

#[path = "expressions.rs"]
mod expressions;
pub use expressions::Expression;

pub type Docs = &'static [&'static str];

pub trait Ts {
    fn ts() -> Type;
}

pub trait Declaration {
    fn declaration() -> Item;
}

pub trait RecordShape {
    fn members() -> Vec<Member>;
}

pub enum Type {
    Name(&'static str),
    Literal(String),
    Apply(&'static str, Vec<Self>),
    Import(&'static str, &'static str, Vec<Self>),
    /// `import("path").name`, as TypeScript prints an inferred cross-package type.
    InferredImport(&'static str, &'static str),
    Array(Box<Self>, bool),
    Union(Vec<Self>),
    Intersection(Vec<Self>),
    Object(Vec<Member>),
    Indexed(Box<Self>, Box<Self>),
    KeyOf(Box<Self>),
    Callback(Vec<Argument>, Box<Self>),
    Query(&'static str),
    Defaulted,
    Syntax(Syntax),
    Expression(Box<Expression>),
    Escape(&'static str),
}

pub struct Argument {
    pub rest: bool,
    pub name: &'static str,
    pub optional: bool,
    pub ty: Type,
}

pub struct Member {
    pub name: &'static str,
    pub optional: bool,
    pub format: MemberFormat,
    pub ty: Type,
    pub docs: Docs,
}

pub enum MemberFormat {
    Readonly,
    Mutable,
    Quoted,
    ReadonlyQuoted,
    Index,
    ReadonlyIndex,
    FirstReadonlyIndex,
    Call,
    Method,
    ComputedReadonly,
    PrivateReadonly,
}

pub struct Generic {
    pub name: &'static str,
    pub constraint: Option<Type>,
    pub default: Option<Type>,
}

pub enum Item {
    Interface {
        exported: bool,
        name: &'static str,
        docs: Docs,
        generic: Vec<Generic>,
        bases: Vec<Type>,
        members: Vec<Member>,
    },
    Alias {
        exported: bool,
        name: &'static str,
        docs: Docs,
        generic: Vec<Generic>,
        ty: Type,
    },
}

#[derive(Default)]
pub struct Counts {
    pub members: usize,
    pub escapes: usize,
}

pub(crate) fn quote(value: &str) -> String {
    let escaped: String = value.chars().flat_map(char::escape_debug).collect();
    format!("'{escaped}'")
}

pub fn literal(value: &str) -> Type {
    Type::Literal(quote(value))
}

/// A double-quoted literal, as TypeScript prints an inferred literal type.
pub fn inferred_literal(value: &str) -> Type {
    let escaped: String = value.chars().flat_map(char::escape_debug).collect();
    Type::Literal(format!("\"{escaped}\""))
}

fn indentation(depth: usize) -> String {
    "  ".repeat(depth)
}

pub(crate) fn docs(lines: Docs, depth: usize) -> String {
    let mut output = String::new();
    for block in lines.split(|line| *line == "\n") {
        output.push_str(&doc_block(block, depth));
    }
    output
}

fn doc_block(lines: &[&str], depth: usize) -> String {
    let indent = indentation(depth);
    match lines {
        [] => String::new(),
        [line] => format!("{indent}/** {line} */\n"),
        _ => {
            let mut text = format!("{indent}/**\n");
            for line in lines {
                let separator = if line.is_empty() { "" } else { " " };
                let _ = writeln!(text, "{indent} *{separator}{line}");
            }
            text + &format!("{indent} */\n")
        }
    }
}

fn arguments(args: &[Argument], counts: &mut Counts, depth: usize) -> String {
    args.iter()
        .map(|argument| {
            let prefix = if argument.rest { "..." } else { "" };
            let suffix = if argument.optional { "?" } else { "" };
            format!(
                "{prefix}{}{suffix}: {}",
                argument.name,
                argument.ty.render(counts, depth, 0)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn applied(name: &str, args: &[Type], counts: &mut Counts, depth: usize) -> String {
    let args = args
        .iter()
        .filter(|ty| !matches!(ty, Type::Defaulted))
        .map(|ty| ty.render(counts, depth, 0))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}<{args}>")
}

impl Type {
    fn precedence(&self) -> u8 {
        match self {
            Self::Callback(..) => 1,
            Self::Union(_) => 2,
            Self::Intersection(_) => 3,
            Self::KeyOf(_) => 4,
            Self::Syntax(syntax) => syntax.precedence(),
            Self::Expression(expression) => expression.precedence(),
            _ => 5,
        }
    }

    pub(crate) fn render(&self, counts: &mut Counts, depth: usize, parent: u8) -> String {
        let precedence = self.precedence();
        let text = match self {
            Self::Name(name) => (*name).to_owned(),
            Self::Literal(text) => text.clone(),
            Self::Apply(name, args) => applied(name, args, counts, depth),
            Self::InferredImport(path, name) => format!("import(\"{path}\").{name}"),
            Self::Import(path, name, args) => {
                let head = format!("import({}).{name}", quote(path));
                if args.is_empty() {
                    head
                } else {
                    applied(&head, args, counts, depth)
                }
            }
            Self::Array(ty, readonly) => {
                let prefix = if *readonly { "readonly " } else { "" };
                format!("{prefix}{}[]", ty.render(counts, depth, precedence))
            }
            Self::Union(types) | Self::Intersection(types) => {
                let separator = if matches!(self, Self::Union(_)) {
                    " | "
                } else {
                    " & "
                };
                let mut output = String::new();
                for (index, ty) in types.iter().enumerate() {
                    let ty = ty.render(counts, depth, precedence);
                    if index > 0 {
                        output.push_str(if ty.starts_with('\n') {
                            separator.trim_end()
                        } else {
                            separator
                        });
                    }
                    output.push_str(&ty);
                }
                if types.len() == 1 && matches!(self, Self::Union(_)) {
                    format!("| {output}")
                } else {
                    output
                }
            }
            Self::Object(members) => {
                let content = render_members(members, counts, depth + 1, false);
                if members.is_empty() {
                    "{}".to_owned()
                } else {
                    format!("{{\n{content}{}}}", indentation(depth))
                }
            }
            Self::Indexed(base, key) => format!(
                "{}[{}]",
                base.render(counts, depth, precedence),
                key.render(counts, depth, 0)
            ),
            Self::KeyOf(ty) => format!("keyof {}", ty.render(counts, depth, precedence)),
            Self::Callback(args, result) => {
                format!(
                    "({}) => {}",
                    arguments(args, counts, depth),
                    result.render(counts, depth, 0)
                )
            }
            Self::Defaulted => String::new(),
            Self::Query(name) => format!("typeof {name}"),
            Self::Syntax(syntax) => syntax.render(counts, depth),
            Self::Expression(expression) => expression.render(counts, depth, parent),
            Self::Escape(text) => {
                counts.escapes += 1;
                (*text).to_owned()
            }
        };
        if precedence < parent {
            format!("({text})")
        } else {
            text
        }
    }
}

pub(crate) fn render_members(
    members: &[Member],
    counts: &mut Counts,
    depth: usize,
    declare_fields: bool,
) -> String {
    let indent = indentation(depth);
    let mut output = String::new();
    for member in members {
        counts.members += 1;
        output.push_str(&docs(member.docs, depth));
        let key = match member.format {
            MemberFormat::Quoted | MemberFormat::ReadonlyQuoted => quote(member.name),
            MemberFormat::ComputedReadonly => format!("[{}]", member.name),
            _ => member.name.to_owned(),
        };
        let suffix = if member.optional { "?" } else { "" };
        let prefix = match member.format {
            MemberFormat::Readonly
            | MemberFormat::ComputedReadonly
            | MemberFormat::ReadonlyQuoted
            | MemberFormat::ReadonlyIndex
            | MemberFormat::FirstReadonlyIndex => "readonly ",
            MemberFormat::PrivateReadonly => "private readonly ",
            _ => "",
        };
        let declare = if declare_fields { "declare " } else { "" };
        if matches!(
            member.format,
            MemberFormat::Index | MemberFormat::ReadonlyIndex | MemberFormat::FirstReadonlyIndex
        ) {
            let index = member.ty.render(counts, depth, 0);
            let _ = writeln!(output, "{indent}{prefix}{index};");
        } else if matches!(member.format, MemberFormat::Method | MemberFormat::Call)
            && let Some(signature) = syntax::method(&member.ty, counts, depth)
        {
            let key = if matches!(member.format, MemberFormat::Call) {
                ""
            } else {
                &key
            };
            let _ = writeln!(output, "{indent}{key}{suffix}{signature};");
        } else {
            let ty = member.ty.render(counts, depth, 0);
            let _ = writeln!(output, "{indent}{declare}{prefix}{key}{suffix}: {ty};");
        }
    }
    output
}

fn signature(
    exported: bool,
    name: &str,
    generic: Vec<Generic>,
    counts: &mut Counts,
) -> (String, String) {
    let prefix = if exported { "export " } else { "" };
    let tail = syntax::generics(&generic, counts, 0);
    (prefix.to_owned(), format!("{name}{tail}"))
}

mod module;
pub use module::Module;

pub fn order_index(mut members: Vec<Member>) -> Vec<Member> {
    if members
        .last()
        .is_some_and(|member| matches!(member.format, MemberFormat::FirstReadonlyIndex))
    {
        members.rotate_right(1);
    }
    members
}

pub(crate) fn facade_generics(generic: &[Generic], counts: &mut Counts) -> String {
    syntax::generics(generic, counts, 0)
}

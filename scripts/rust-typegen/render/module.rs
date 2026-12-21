use std::fmt::Write as _;

use super::{Counts, Declaration, Docs, Item, RecordShape, docs, quote, render_members, signature};

#[derive(Default)]
pub struct Module {
    text: String,
    pub counts: Counts,
}

impl Module {
    pub fn line(&mut self, line: &str) {
        let _ = writeln!(self.text, "{line}");
    }

    pub fn module_docs(&mut self, comments: Docs) {
        if !comments.is_empty() {
            self.text.push_str(&docs(comments, 0));
            self.line("");
        }
    }

    pub fn import(&mut self, head: &str, names: &[&str], path: &str) {
        self.line(&format!(
            "{head} {{ {} }} from {}",
            names.join(", "),
            quote(path)
        ));
    }

    pub fn link(&mut self, head: &str, names: &[&str], path: Option<&str>) {
        if let Some(path) = path {
            self.import(head, names, path);
        } else {
            self.line(&format!("{head} {{ {} }}", names.join(", ")));
        }
    }

    pub fn star(&mut self, path: &str) {
        self.line(&format!("export type * from {}", quote(path)));
    }

    pub fn fields<T: RecordShape>(&mut self) {
        self.text
            .push_str(&render_members(&T::members(), &mut self.counts, 1, true));
    }

    pub fn type_exports(&mut self, names: &[&str], path: Option<&str>) {
        let from = path.map_or_else(String::new, |path| format!(" from {}", quote(path)));
        self.line("export type {");
        for name in names {
            self.line(&format!("  {name},"));
        }
        self.line(&format!("}}{from}"));
    }

    pub fn type_bindings(&mut self, names: &[&str]) {
        for name in names {
            self.line(&format!("  {name},"));
        }
    }

    pub fn item<T: Declaration>(&mut self) {
        match T::declaration() {
            Item::Interface {
                exported,
                name,
                docs,
                generic,
                bases,
                members,
            } => {
                self.docs_inline(docs);
                let (prefix, name) = signature(exported, name, generic, &mut self.counts);
                let mut head = format!("{prefix}interface {name}");
                if !bases.is_empty() {
                    let bases = bases
                        .iter()
                        .map(|base| base.render(&mut self.counts, 0, 0))
                        .collect::<Vec<_>>();
                    head.push_str(" extends ");
                    head.push_str(&bases.join(", "));
                }
                if members.is_empty() {
                    self.line(&format!("{head} {{}}"));
                } else {
                    self.line(&format!("{head} {{"));
                    self.text
                        .push_str(&render_members(&members, &mut self.counts, 1, false));
                    self.line("}");
                }
            }
            Item::Alias {
                exported,
                name,
                docs,
                generic,
                ty,
            } => {
                self.counts.members += 1;
                self.docs_inline(docs);
                let (prefix, name) = signature(exported, name, generic, &mut self.counts);
                let ty = ty.render(&mut self.counts, 0, 0);
                let separator = if ty.starts_with('\n') { "" } else { " " };
                self.line(&format!("{prefix}type {name} ={separator}{ty}"));
            }
        }
        self.line("");
    }

    fn docs_inline(&mut self, lines: Docs) {
        self.text.push_str(&docs(lines, 0));
    }

    pub fn section(&mut self) {
        self.line("// @generated section boundary");
    }

    pub fn finish(&self) -> String {
        self.text.trim_end().to_owned() + "\n"
    }
}

//! Compile finite host facts to specialized decision trees. The ordering of
//! the inputs is observable: if two subtrees agree, skip the later getter.
//! No predicates are executed by a runtime interpreter.
use super::{Module, quote};

pub(super) fn decision<const N: usize>(
    m: &mut Module,
    name: &str,
    arguments: &str,
    fields: [&str; N],
    choose: fn([bool; N]) -> &'static str,
) {
    #[derive(PartialEq)]
    enum Choice {
        Result(&'static str),
        Read(String, Box<Self>, Box<Self>),
    }
    impl Choice {
        // A shared terminal or subtree needs only one copy. Preserve
        // left-to-right short circuiting, including observable reads.
        fn branch(test: &str, yes: Self, no: Self) -> Self {
            if yes == no { return no; }
            match (yes,no) {
                (Self::Read(other, both, otherwise), no) if *otherwise == no =>
                    Self::Read(format!("({test}) && ({other})"),both,otherwise),
                (yes,Self::Read(other, either, otherwise)) if yes == *either =>
                    Self::Read(format!("({test}) || ({other})"),either,otherwise),
                (yes,no) => Self::Read(test.into(),Box::new(yes),Box::new(no)),
            }
        }
        fn emit(&self, m: &mut Module, indent: &str) {
            match self {
                Self::Result(kind) => m.line(&format!("{indent}return {} as const", quote(kind))),
                Self::Read(test, yes, no) => {
                    if let Self::Result(kind) = yes.as_ref() {
                        m.line(&format!("{indent}if ({test}) return {} as const",quote(kind)));
                    } else {
                        m.line(&format!("{indent}if ({test}) {{"));
                        yes.emit(m, &format!("{indent}  "));
                        m.line(&format!("{indent}}}"));
                    }
                    no.emit(m, indent);
                }
            }
        }
    }
    fn build<'a, const N: usize>(
        fields: &[&'a str; N],
        index: usize,
        facts: &mut [bool; N],
        choose: fn([bool; N]) -> &'static str,
    ) -> Choice {
        let Some(field) = fields.get(index) else {
            return Choice::Result(choose(*facts));
        };
        facts[index] = false;
        let no = build(fields, index + 1, facts, choose);
        facts[index] = true;
        let yes = build(fields, index + 1, facts, choose);
        Choice::branch(field,yes,no)
    }
    assert!(N <= 12);
    let root = build(&fields, 0, &mut [false; N], choose);
    m.line(&format!("export function {name}({arguments}) {{"));
    root.emit(m, "  ");
    #[cfg(test)]
    verify_branches(name, &fields, choose, &m.finish());
    m.line("}");
}

#[cfg(test)]
fn verify_branches<const N: usize>(
    name: &str, fields: &[&str; N], choose: fn([bool; N]) -> &'static str, emitted: &str,
) {
    // Exercise the actual emitted conditionals in V8. Substitute only the
    // boundary facts, leaving branch polarity, exits and results intact.
    let marker = format!("export function {name}(");
    let mut body = emitted.rsplit_once(&marker).unwrap().1.split_once('\n').unwrap().1
        .replace(" as const", "");
    // Use placeholders to avoid substituting overlapping expression names.
    let mut expressions: Vec<_> = fields.iter().enumerate().collect();
    expressions.sort_by_key(|(_,field)| std::cmp::Reverse(field.len()));
    for (index, field) in expressions {
        body = body.replace(&format!("({field})"), &format!("(facts[{index}])"));
    }
    let results: Vec<_> = (0..1usize << N).map(|mask| {
        choose(std::array::from_fn(|bit| mask & (1 << bit) != 0))
    }).collect();
    let code = format!(r#"
        const expected = {results:?}
        function emitted(facts) {{ {body} }}
        for (const [mask, answer] of expected.entries()) {{
          const input = Array.from({{length:{N}}}, (_, bit) => Boolean(mask & (1 << bit)))
          if (emitted(input) !== answer) throw Error('{name} mask ' + mask)
        }}"#);
    assert!(std::process::Command::new("node").args(["-e", &code]).status().unwrap().success(), "{name}");
}

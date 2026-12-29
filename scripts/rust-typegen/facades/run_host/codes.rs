//! Reuse the primitive session code points. Only literal objects are emitted.
use super::Module;
include!("../../../../rust/core/src/run_engine/host_plan/fields.rs");

fn camel(key: &str) -> String {
    let mut next = false;
    let mut name = String::new();
    for c in key.chars() {
        if c == '_' {
            next = true;
        } else {
            name.push(if next {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            });
            next = false;
        }
    }
    name
}

pub(super) fn emit(m: &mut Module) {
    macro_rules! codes {
        ($name:ident { $($key:ident: $value:literal),+ $(,)? }) => {
            m.line(concat!("export const ", stringify!($name), " = {"));
            $(m.line(&format!("  {}: {},", camel(stringify!($key)), $value));)+
            m.line("} as const");
        };
    }
    session_fields!(codes, codes, codes, codes);
}

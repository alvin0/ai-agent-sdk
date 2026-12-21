//! Compile each ordered Rust JSON layout twice. The object API borrows strings,
//! while fetch needs the same slots escaped exactly once in their wire order.
use super::Module;
#[path = "../../../../rust/core/src/wire/chat/request/slot_layout.rs"]
mod layout;

enum Target {
    Object,
    Body,
}

pub(super) fn outputs(m: &mut Module) {
    m.import("import type", &["WireRequest"], "../wire.ts");
    m.line("type Envelope = { prefix: string; suffix: string }");
    for target in [Target::Object, Target::Body] {
        render(m, target);
    }
}

fn render(m: &mut Module, target: Target) {
    let (name, result, init, finish) = match target {
        Target::Body => (
            "render",
            "string",
            "let output = config.prefix",
            "output + config.suffix",
        ),
        Target::Object => (
            "restore",
            "WireRequest",
            "const body = JSON.parse(config.prefix) as WireRequest",
            "body",
        ),
    };
    m.line("");
    m.line(&format!(
        "export function {name}(packet: string, config: Envelope, values: string[]): {result} {{"
    ));
    m.line(&format!("  {init}"));
    m.line("  let offset = 0");
    m.line("  for (let index = 0; index < packet.length; index++) {");
    if matches!(target, Target::Body) {
        m.line("    if (index) output += ','");
    }
    m.line("    switch (packet[index]) {");
    for op in b"uact" {
        let parts = layout::fragments(*op);
        assert!(parts.len() > 1);
        let assignment = match target {
            Target::Object => format!("body.messages.push({})", parts.join("values[offset++]!")),
            Target::Body => {
                let quoted = parts.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>();
                format!("output += {}", quoted.join(" + JSON.stringify(values[offset++]!) + "))
            }
        };
        m.line(&format!("      case '{}': {assignment}; break", char::from(*op)));
    }
    m.line("      default: throw new TypeError('Invalid message operation')");
    m.line("    }");
    m.line("  }");
    m.line("  if (offset !== values.length) throw new TypeError('Invalid message field count')");
    m.line(&format!("  return {finish}"));
    m.line("}");
}

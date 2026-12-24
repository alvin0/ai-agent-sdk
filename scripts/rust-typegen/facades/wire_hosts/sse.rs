use super::Module;
#[path = "../../../../rust/core/src/http/decoder/layout.rs"]
mod layout;
use layout::{CARRY, CARRY_BYTES, EVENT, EVENT_BYTES, HEADER, HEADER_BYTES, MISSING_NAME, RESUME, WORD};

enum Field {
    Number,
    Bytes { flag: u32 },
}

pub(super) fn emit(m: &mut Module) {
    use Field::{Bytes, Number};
    m.line(&format!("export const packetHeaderBytes = {HEADER_BYTES}"));
    m.line(&format!("export const eventHeaderBytes = {EVENT_BYTES}"));
    reader(m, "header", HEADER, [Number, Number, Number], 0);
    reader(
        m,
        "carry",
        CARRY,
        [Bytes { flag: RESUME }, Bytes { flag: 0 }],
        CARRY_BYTES,
    );
    m.line(&format!("export const absentEventName = {MISSING_NAME}"));
    for (column, field) in EVENT.iter().enumerate().skip(1) {
        m.line(&format!("export const {field}LengthOffset = {}", column * WORD));
    }
}

// Compile the fixed columns and the variable-width sections into ordinary
// DataView reads. No runtime table or tag dispatch is needed per SSE event.
fn reader<const N: usize>(m: &mut Module, name: &str, names: [&str; N], fields: [Field; N], start: usize) {
    let spans = matches!(fields.first(), Some(Field::Bytes { .. }));
    let input = if spans { "payload: Uint8Array" } else { "view: DataView" };
    m.line(&format!("export function {name}({input}) {{"));
    if spans {
        m.line(&format!(
            "  const view = new DataView(payload.buffer, payload.byteOffset, {start})"
        ));
        m.line(&format!("  let offset = {start}"));
    }
    let mut outputs = Vec::new();
    for (i, (field, kind)) in names.into_iter().zip(fields).enumerate() {
        let read = format!("view.getUint32({}, true)", i * WORD);
        outputs.push(field.to_owned());
        match kind {
            Field::Number => m.line(&format!("  const {field} = {read}")),
            Field::Bytes { flag } => {
                if flag != 0 {
                    m.line(&format!("  const {field}Flag = {read} >= {flag}"));
                    outputs.push(format!("{field}Flag"));
                }
                let len = if flag == 0 {
                    read
                } else {
                    format!("({read} & {})", flag - 1)
                };
                if flag == 0 {
                    m.line(&format!("  const {field}Length = {len}"));
                    m.line(&format!("  const {field} = {field}Length ? payload.subarray(offset, offset += {field}Length) : undefined"));
                } else {
                    m.line(&format!("  const {field} = payload.subarray(offset, offset += {len})"));
                }
            }
        }
    }
    if spans {
        outputs.push("rest: payload.subarray(offset)".into());
    }
    m.line(&format!("  return {{ {} }}", outputs.join(", ")));
    m.line("}");
}

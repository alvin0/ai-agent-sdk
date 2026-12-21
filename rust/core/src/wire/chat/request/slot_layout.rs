// The byte encoder and the borrowed-string encoder share one wire format.
// Interleave these literals with successive quoted host strings.
pub(super) fn fragments(op: u8) -> &'static [&'static str] {
    match op {
        b'u' => &[r#"{"role":"user","content":"#, "}"],
        b'a' => &[r#"{"role":"assistant","content":"#, "}"],
        b'c' => &[
            r#"{"role":"assistant","tool_calls":[{"id":"#,
            r#","type":"function","function":{"name":"#,
            r#","arguments":"#,
            "}}]}",
        ],
        b't' => &[r#"{"role":"tool","tool_call_id":"#, r#","content":"#, "}"],
        _ => &[],
    }
}

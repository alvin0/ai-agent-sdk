//! Stable host capture vocabulary. Only data is exported by typegen.
pub const ASSISTANT: &str = "assistant";
pub const MESSAGE_KINDS: [&str; 3] = ["user", ASSISTANT, "tool-result"];
pub const APPEND: &str = "append";
pub const TEXT_CAPTURE: &str = concat!(
    r#"{
  "entry": { "prototype": "Object", "own": ["event","surfaceOp","seq"], "values": {"surfaceOp":"append"} },
  "event": { "prototype": "Object", "own": ["kind","message"], "values": {"kind":"user"} },
  "message": { "prototype": "Object", "own": ["id","role","content","source"], "#,
    r#""types": {"id":"string","role":"string"} },
  "content": { "array": true, "own": ["0"], "values": {"length":1} },
  "source": { "prototype": "Object", "own": ["kind"], "values": {"kind":"user"} },
  "block": { "prototype": "Object", "own": ["type","text"], "values": {"type":"text"}, "#,
    r#""types": {"text":"string"}, "absent": ["phase","annotations"] }
}"#
);

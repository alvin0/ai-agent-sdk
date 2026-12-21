pub(crate) const DESCRIPTION: &str = concat!(
    "Submit the self-check only when the user objective and constraints are fully satisfied. ",
    "After acceptance, give the user the final answer."
);

pub(crate) const PARAMETERS: &str = r#"{
    "type": "object",
    "properties": {
        "summary": { "type": "string", "description": "Concise statement of what was completed." },
        "evidence": {
            "type": "array",
            "items": { "type": "string" },
            "description": "Concrete checks or tool results showing the objective is satisfied."
        }
    },
    "required": ["summary", "evidence"],
    "additionalProperties": false
}"#;

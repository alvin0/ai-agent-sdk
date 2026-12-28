use super::{Assembly, json};

impl Assembly {
    /// Label the text of a reply that calls disabled tools. Returns false, and labels nothing, if no
    /// text in it answers. Text without a label answers only behind the last call.
    pub(in crate::run_engine) fn label_forced_answer(&mut self) -> bool {
        let last_call = self.blocks.iter().rposition(|block| block.kind == "tool-call");
        let answers = self.blocks.iter().enumerate().any(|(index, block)| {
            let labelled = block.fields.get("phase").map(|phase| phase != "commentary");
            let text = block.fields.get("text").and_then(serde_json::Value::as_str);
            block.kind == "text"
                && labelled.unwrap_or(last_call.is_none_or(|last| index > last))
                && text.is_some_and(|text| !crate::provider_http::policy::js_trim(text).is_empty())
        });
        if answers {
            self.label_text_after(false, last_call);
        }
        answers
    }

    pub(in crate::run_engine) fn label_process_text(&mut self) {
        for block in &mut self.blocks {
            if block.kind == "text" {
                block.fields.insert("phase".into(), json!("commentary"));
            }
        }
    }

    pub(in crate::run_engine) fn label_text(&mut self, had_tool_calls: bool) {
        let last_native_call = self.blocks.iter().rposition(|block| block.kind == "native-tool-call");
        self.label_text_after(had_tool_calls, last_native_call);
    }

    fn label_text_after(&mut self, had_tool_calls: bool, last_call: Option<usize>) {
        for (index, block) in self.blocks.iter_mut().enumerate() {
            if block.kind != "text" || block.fields.contains_key("phase") {
                continue;
            }
            let commentary = had_tool_calls || last_call.is_some_and(|last| index < last);
            let phase = if commentary { "commentary" } else { "final-answer" };
            block.fields.insert("phase".into(), json!(phase));
        }
    }
}

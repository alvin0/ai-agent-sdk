use super::{Assembly, json};

impl Assembly {
    pub(in crate::run_engine) fn label_forced_text(&mut self) {
        let last_call = self.blocks.iter().rposition(|block| block.kind == "tool-call");
        self.label_text_after(false, last_call);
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

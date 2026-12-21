//! A projection is one host traversal for capture and one for materialization.
//! User placeholders can mutate later blocks. Render a missing identity at
//! the point of use, never during capture or ahead of its observable reads.
use super::{Images, Js, JsResult};
use crate::image_retention::{
    ImageRetentionSummary, ImageRetentionWindow, image_retention_window, summarize_image_retention,
};

impl<J: Js> Images<J> {
    pub(super) fn messages(&self, messages: J::Value, policy: &J::Value) -> JsResult<J> {
        let js = self.js;
        let total = self.total(&messages)?;
        let keep = js.numeric(&js.get_static(policy, "keepLatest")?).unwrap_or_default();
        let limit = image_retention_window(total, keep, ImageRetentionWindow::KeepLatest);
        self.apply_window("messages", messages, limit)
    }

    pub(super) fn apply_window(&self, name: &'static str, source: J::Value, limit: f64) -> JsResult<J> {
        self.packet(name, self.project_window(name, source, limit)?)
    }

    pub(super) fn packet(&self, name: &str, (value, summary): (J::Value, ImageRetentionSummary)) -> JsResult<J> {
        let js = self.js;
        let metrics = js.record_static(&[
            ("imagesPruned", js.number(summary.images_pruned)),
            ("bytesSaved", js.number(summary.bytes_saved)),
        ])?;
        js.record(&[
            (name, value),
            ("metrics", self.freeze(metrics)?),
            ("serializedBytesDelta", js.number(summary.serialized_bytes_delta)),
        ])
    }

    pub(super) fn project_window(
        &self,
        name: &'static str,
        source: J::Value,
        limit: f64,
    ) -> JsResult<J, (J::Value, ImageRetentionSummary)> {
        let js = self.js;
        let (value, summary) = if limit > 0. {
            let cache = self.projection_cache()?;
            // The public order is the occurrence order, not object identity.
            // A callback may mutate a later slot; resolve its live value only
            // when the host reaches that selected ordinal.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "positive window bounded by captured image count"
            )]
            let selected = (0..limit.floor() as u32).flat_map(u32::to_ne_bytes).collect();
            let packet = self.api(name, &[source, js.own_bytes(selected)?, cache, self.policy.clone()])?;
            let bytes = js.copy_bytes(&js.get_static(&packet, "bytes")?)?;
            let deltas = bytes
                .as_chunks::<8>()
                .0
                .iter()
                .copied()
                .map(f64::from_ne_bytes)
                .collect::<Vec<_>>();
            let summary = summarize_image_retention(&deltas, 0..0).map_err(|e| js.error("Error", &e.to_string()))?;
            (js.get_static(&packet, "value")?, summary)
        } else {
            (source, ImageRetentionSummary::default())
        };
        Ok((value, summary))
    }
}

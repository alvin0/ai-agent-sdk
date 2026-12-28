//! Public journal access for a persistent session. The append-only row offset
//! allows the publisher to reuse already materialized rows and messages.
use super::JsonSession;
use crate::run_engine::{
    Fault, HistoryEvent,
    history_log::{Full, HistoryLog, Images, Row},
    history_surface::{Operation, Sequence},
    host_executor::WireAction,
    request_images::Counts,
    wire::{WireFault, decode, encode},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ViewRequest {
    after: usize,
    surface: bool,
    images: Option<ImageRequest>,
    /// How many image changes the reader has seen. A journal that keeps all
    /// images has none, and its reader does not ask.
    pruned: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ImageRequest {
    Report,
    Configure(Option<Images>),
    Record(Counts),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View<'a, T> {
    rows: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pruned: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changed: Vec<&'a Row<HistoryEvent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    surface: Option<&'a [Sequence]>,
}

fn committed<T: Serialize>(rows: T) -> Result<String, WireFault> {
    encode(&WireAction::<_, _>::Emit {
        key: "accept",
        args: (rows,),
    })
}

impl JsonSession {
    pub fn has_unanswered_input(&self) -> bool {
        self.active
            .as_ref()
            .map_or(self.waiting.count(), |active| active.run.injected.count())
            > 0
            || self.log.has_unanswered_input()
    }

    pub fn history_view(&self, input: &str) -> Result<String, WireFault> {
        publish(&self.log, decode(input)?)
    }

    pub fn history_generation(&self) -> u32 {
        self.log.generation()
    }

    pub fn history_append(&mut self, input: &str) -> Result<String, WireFault> {
        let rows = match self.log.append_host(input) {
            Ok(rows) => rows,
            Err(error) => return rejected(error),
        };
        let replacement = rows.iter().any(|row| matches!(row.surface_op, Operation::Replace(_)));
        let output = committed(rows)?;
        let appended = rows.iter().filter_map(|row| row.event.message());
        if let Some(active) = &mut self.active {
            let added = appended.cloned().collect::<Vec<_>>();
            active.run.reconcile_objective(added.iter()).map_err(WireFault::Run)?;
            let position = active.committed_messages.min(active.run.history.len());
            if replacement {
                let visible = self.log.messages().cloned().collect::<Vec<_>>();
                active.committed_messages = visible.len();
                drop(active.run.history.splice(..position, visible));
                active.run.hide_calls(self.log.hidden_calls());
                active.run.refresh_context_history();
            } else {
                active.committed_messages = position.saturating_add(added.len());
                drop(active.run.history.splice(position..position, added));
            }
        } else if replacement {
            self.history = self.log.messages().cloned().collect();
        } else {
            self.history.extend(appended.cloned());
        }
        Ok(output)
    }
}

pub(super) fn view(
    journal: &mut crate::run_engine::history_log::captured::Journal,
    input: &str,
) -> Result<String, WireFault> {
    let request: ViewRequest = decode(input)?;
    if request.images.is_none()
        && let Some(visible) = journal.published_prefix(request.after)
    {
        return encode(&View {
            rows: [(); 0],
            pruned: request.pruned,
            changed: Vec::new(),
            surface: request.surface.then_some(visible),
        });
    }
    journal.promote()?;
    if let Some(ImageRequest::Configure(images)) = request.images {
        journal.log.configure_images(images)?;
        return journal.log.image_report();
    }
    publish(&journal.log, request)
}

fn publish(log: &HistoryLog, view: ViewRequest) -> Result<String, WireFault> {
    match view.images {
        None => {}
        Some(ImageRequest::Report) => return log.image_report(),
        Some(ImageRequest::Record(counts)) => return log.record_images(counts).map(|()| "null".into()),
        // Only the owner of a journal sets its policy.
        Some(ImageRequest::Configure(_)) => return Err(WireFault::Run(Fault::InvalidConfig)),
    }
    let rows = log
        .snapshot()
        .after(view.after)
        .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
    let surface = view
        .surface
        .then(|| log.surface().map(|entry| entry.seq).collect::<Vec<_>>());
    let (pruned, changed) = view
        .pruned
        .map(|seen| log.changed_rows(seen))
        .map_or_else(Default::default, |(total, changed)| (Some(total), changed));
    let output = View {
        rows,
        pruned,
        changed,
        surface: surface.as_deref(),
    };
    if view.after == 0 && pruned.is_none() {
        log.encode_full(Full::View(output.surface))
    } else {
        encode(&output)
    }
}

pub(super) fn append_detached(log: &mut HistoryLog, input: &str) -> Result<String, WireFault> {
    match log.append_host(input) {
        Ok(rows) => committed(rows),
        Err(error) => rejected(error),
    }
}

fn rejected(error: WireFault) -> Result<String, WireFault> {
    let capacity = matches!(
        error,
        WireFault::Run(Fault::HistoryEntries { .. } | Fault::HistoryEntryBytes { .. } | Fault::HistoryBytes { .. })
    );
    encode(&WireAction::<_, _>::Emit {
        key: if capacity { "range" } else { "invalid" },
        args: (error.to_string(),),
    })
}

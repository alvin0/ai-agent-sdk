//! Adapt delivery batches to a demand-driven agent stream.
use super::{Error, HttpModel, Job, ModelRequest, StreamChunk, call, mpsc, oneshot};
use crate::{Model, ModelStream};
use std::{pin::Pin, sync::Arc, task::Poll};

pub(super) type Observer = Arc<dyn Fn(&StreamChunk) + Send + Sync>;

impl HttpModel {
    /// Observe each decoded provider event on demand, including replay and
    /// extension fields. Off by default. A panicking observer cannot fail a run.
    pub fn on_protocol_chunk(mut self, callback: impl Fn(&StreamChunk) + Send + Sync + 'static) -> Self {
        self.observer = Some(Arc::new(callback));
        self
    }
}

use crate::runtime::{ModelDiscovery, ResolvedModelInfo};
impl Model for HttpModel {
    fn list_models(&self, provider: String, _cancel: crate::Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        let result = ResolvedModelInfo::catalog(&provider, self.catalog(), |id| self.resolve_model(id));
        Box::pin(async move { result })
    }

    fn resolve_model(&self, provider: String, id: String, _cancel: crate::Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        if self.plan.is_none() {
            return Box::pin(async move { Ok(ResolvedModelInfo::new(provider, id)) });
        }
        let result = self.resolve_model(&id).map(|entry| entry.on_route(provider));
        Box::pin(async move { result })
    }

    fn input_modalities(&self, model: &str) -> Option<&[crate::InputModality]> {
        self.plan.as_ref()?.input_modalities(model)
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let (output, mut input) = mpsc::channel(1);
        let (end, mut terminal) = oneshot::channel();
        let cancel = request.cancel.clone();
        let mut rows = Vec::new().into_iter();
        let job = Job {
            request,
            output,
            end,
            retry: self.retry.clone(),
            settings: self.settings.clone(),
        };
        let mut pending = Some((self.jobs.clone(), job));
        let mut consumed: Option<oneshot::Sender<()>> = None;
        let mut done = false;
        let observer = self.observer.clone();
        let observe = move |item: StreamChunk| {
            if let Some(callback) = &observer {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(&item)));
            }
            item
        };
        call::model_stream(move |cx| {
            if done {
                return Poll::Ready(None);
            }
            if let Some((jobs, job)) = pending.take() {
                let _ = jobs.send(job);
            }
            // A terminal receipt retires all pending delivery tickets.
            if let Poll::Ready(result) = Pin::new(&mut terminal).poll(cx) {
                done = true;
                let status = result.unwrap_or_else(|_| Err(Error::host("HTTP provider worker stopped")));
                return Poll::Ready(status.err().map(Err));
            }
            if cancel.reason().is_some() {
                return Poll::Pending;
            }
            if let Some(chunk) = rows.next() {
                return Poll::Ready(Some(Ok(observe(chunk))));
            }
            if let Some(previous) = consumed.take() {
                let _ = previous.send(());
            }
            match input.poll_recv(cx) {
                Poll::Ready(Some((batch, ack))) => {
                    consumed = Some(ack);
                    rows = batch.into_iter();
                    let first = rows
                        .next()
                        .map(&observe)
                        .ok_or_else(|| Error::host("Empty HTTP delivery"));
                    Poll::Ready(Some(first))
                }
                // The sender can disappear just before the worker posts its result.
                _ => Poll::Pending,
            }
        })
    }
}

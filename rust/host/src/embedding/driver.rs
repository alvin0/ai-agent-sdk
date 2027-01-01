use super::{
    BatchResult, CallOptions, EmbeddingBatch, EmbeddingError, EmbeddingMany, EmbeddingModel, Item, ProviderError,
    Purpose,
    output::{Storage, invalid, position},
};
use ai_agent_sdk_core::embedding::engine::{Batch, CacheFacts, Call, Effect, Input, Receipt, Request, VectorFacts};
use std::{
    future::{Future, poll_fn},
    pin::pin,
    sync::Arc,
    task::Poll,
    time::Duration,
};
use tokio::task::JoinSet;

enum Message {
    Reply(u32, Result<BatchResult, ProviderError>),
    Written(u32, BatchResult),
    Timer(Receipt),
}

struct Driver<'a> {
    model: &'a EmbeddingModel,
    prepared: Arc<super::Dispatch>,
    texts: Vec<Arc<str>>,
    purpose: Purpose,
    keys: Arc<Vec<String>>,
    cancel: crate::Cancel,
    storage: Storage,
    tasks: JoinSet<Message>,
}

pub(super) async fn execute(
    model: &EmbeddingModel,
    texts: Vec<Arc<str>>,
    purpose: Purpose,
    options: CallOptions,
) -> Result<EmbeddingMany, EmbeddingError> {
    let mut settings = (*model.settings).clone();
    if let Some(id) = options.expected_space {
        settings.expected_space = ai_agent_sdk_core::embedding::engine::ExpectedSpace::Id(id);
    }
    let inputs = texts
        .iter()
        .map(|text| Input::text(text, model.cache.is_some()))
        .collect::<Result<_, _>>()?;
    let request = Request {
        settings,
        purpose: Some(purpose),
        space: None,
        custom_estimator: false,
    };
    let prepared = tokio::select! {
        biased;
        _=options.cancel.cancelled()=>return Err(EmbeddingError::Cancelled(super::Cancellation::Call)),
        result=model.provider.prepare()=>result.map_err(EmbeddingError::Provider)?,
    };
    let mut call = Call::new(request, inputs)?;
    let mut driver = Driver {
        model,
        prepared,
        texts,
        purpose,
        cancel: options.cancel.clone(),
        storage: Storage::default(),
        keys: Arc::default(),
        tasks: JoinSet::new(),
    };
    let result = {
        let mut cancelled = pin!(options.cancel.cancelled());
        let mut work = pin!(driver.run(&mut call));
        poll_fn(|context| {
            if cancelled.as_mut().poll(context).is_ready() {
                return Poll::Ready(None);
            }
            work.as_mut().poll(context).map(Some)
        })
        .await
    };
    if let Some(result) = result
        && options.cancel.reason().is_none()
    {
        return result;
    }
    driver.tasks.shutdown().await;
    call.resume(Receipt::Cancelled)?;
    Err(invalid())
}

impl Driver<'_> {
    async fn run(&mut self, call: &mut Call) -> Result<EmbeddingMany, EmbeddingError> {
        let mut receipt = Receipt::Poll { cancelled: false };
        loop {
            receipt = match call.resume(receipt)? {
                Effect::Read(keys) => self.read(keys).await?,
                Effect::Send(batch) => {
                    self.send(batch)?;
                    Receipt::Poll { cancelled: false }
                }
                Effect::End(..) => Receipt::Poll { cancelled: false },
                Effect::Write(id) => {
                    self.write(id)?;
                    Receipt::Poll { cancelled: false }
                }
                Effect::Wait { batch, delay_ms, .. } => {
                    self.tasks.spawn(timer(self.model.clock.clone(), batch, delay_ms));
                    Receipt::Poll { cancelled: false }
                }
                Effect::Draw(id) => draw(self.model.random.as_ref(), id)?,
                Effect::Pending => self.receive().await?,
                Effect::Collect => Receipt::Usage(
                    self.storage
                        .responses
                        .values()
                        .map(|r| r.usage.map(Into::into))
                        .collect(),
                ),
                Effect::Finish(outcome) => return self.storage.publish(outcome),
                Effect::CheckLengths | Effect::Measure(_) => return Err(invalid()),
            };
        }
    }

    async fn read(&mut self, keys: Vec<String>) -> Result<Receipt, EmbeddingError> {
        let cache = self.model.cache.as_ref().ok_or_else(invalid)?;
        self.keys = Arc::new(keys);
        let mut facts = Vec::with_capacity(self.keys.len());
        for (index, key) in (0..).zip(self.keys.iter()) {
            let entry = cache.get(key).await;
            facts.push(entry.as_ref().map(|e| CacheFacts {
                space: e.space.clone(),
                vector: VectorFacts::read(index, &e.values, false),
            }));
            self.storage.hits.push(entry);
        }
        Ok(Receipt::Read {
            rows: facts,
            cancelled: self.cancel.reason().is_some(),
        })
    }

    fn send(&mut self, batch: Batch) -> Result<(), EmbeddingError> {
        let items = batch
            .indexes
            .into_iter()
            .map(|index| {
                let text = self.texts.get(position(index)?).ok_or_else(invalid)?.clone();
                Ok(Item { index, text })
            })
            .collect::<Result<_, EmbeddingError>>()?;
        let model = self.model;
        let prepared = self.prepared.clone();
        let limiter = model.limiter.clone();
        let request = EmbeddingBatch {
            model: model.model.clone(),
            dimensions: model.dimensions,
            truncation: model.settings.truncation,
            purpose: self.purpose,
            items,
            cancel: self.cancel.clone(),
        };
        self.tasks.spawn(async move {
            let result = dispatch(prepared, limiter, request).await;
            Message::Reply(batch.id, result)
        });
        Ok(())
    }

    fn write(&mut self, id: u32) -> Result<(), EmbeddingError> {
        let cache = self.model.cache.clone().ok_or_else(invalid)?;
        let response = self.storage.responses.remove(&id).ok_or_else(invalid)?;
        let keys = self.keys.clone();
        let space = self.model.settings.profile.space();
        self.tasks.spawn(async move {
            store(cache.as_ref(), &keys, &space, &response).await;
            Message::Written(id, response)
        });
        Ok(())
    }

    async fn receive(&mut self) -> Result<Receipt, EmbeddingError> {
        let message =
            self.tasks
                .join_next()
                .await
                .ok_or_else(invalid)?
                .map_err(|error| match error.try_into_panic() {
                    Ok(payload) => std::panic::resume_unwind(payload),
                    Err(cancelled) => EmbeddingError::Configuration(cancelled.to_string()),
                })?;
        Ok(match message {
            Message::Reply(batch, Err(failure)) => Receipt::Failed {
                batch,
                failure,
                cancelled: false,
            },
            Message::Reply(id, Ok(response)) => {
                let facts = response
                    .vectors
                    .iter()
                    .map(|v| VectorFacts::read(v.index, &v.values, v.truncated))
                    .collect();
                self.storage.responses.insert(id, response);
                Receipt::Sent(id, facts)
            }
            Message::Written(id, response) => {
                self.storage.responses.insert(id, response);
                Receipt::Written(id)
            }
            Message::Timer(receipt) => receipt,
        })
    }
}

async fn dispatch(
    prepared: Arc<super::Dispatch>,
    limiter: Option<Arc<super::Semaphore>>,
    request: EmbeddingBatch,
) -> Result<BatchResult, ProviderError> {
    let _permit = match limiter {
        None => None,
        Some(limiter) => Some(
            limiter
                .acquire_owned()
                .await
                .map_err(|_| ProviderError::new("ABORTED", "embedding limiter closed"))?,
        ),
    };
    prepared(request).await
}

fn draw(random: &dyn crate::Random, id: u32) -> Result<Receipt, EmbeddingError> {
    let mut bytes = [0; 4];
    random
        .fill(&mut bytes)
        .map_err(|e| EmbeddingError::Configuration(e.to_string()))?;
    Ok(Receipt::Drawn(
        id,
        f64::from(u32::from_ne_bytes(bytes)) / 4_294_967_296.0,
    ))
}

async fn timer(clock: Arc<dyn crate::Clock>, batch: u32, delay_ms: f64) -> Message {
    let start = clock.now().elapsed_ms;
    tokio::time::sleep(Duration::from_secs_f64(delay_ms / 1000.0)).await;
    Message::Timer(Receipt::Waited {
        batch,
        elapsed_ms: clock.now().elapsed_ms - start,
        cancelled: false,
    })
}

async fn store(cache: &dyn super::EmbeddingCache, keys: &[String], space: &str, response: &BatchResult) {
    for vector in &response.vectors {
        let key = position(vector.index).ok().and_then(|i| keys.get(i));
        let Some(key) = key else { continue };
        cache.set(key, space, &vector.values).await;
    }
}

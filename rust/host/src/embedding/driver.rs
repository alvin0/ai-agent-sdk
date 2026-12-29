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
use tokio::{task::JoinSet, time::Instant};

enum Message {
    Reply(u32, Result<BatchResult, ProviderError>),
    Written(u32, BatchResult),
    Timer(Receipt),
}

struct Driver<'a> {
    model: &'a EmbeddingModel,
    texts: Vec<Arc<str>>,
    purpose: Purpose,
    keys: Arc<Vec<String>>,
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
    settings.expected_space = options.expected_space.or(settings.expected_space);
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
    let mut call = Call::new(request, inputs)?;
    let mut driver = Driver {
        model,
        texts,
        purpose,
        storage: Storage::default(),
        keys: Arc::default(),
        tasks: JoinSet::new(),
    };
    let mut cancellation = options.cancel.0.subscribe();
    let result = {
        let mut cancelled = pin!(cancellation.wait_for(|v| *v));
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
        && !options.cancel.is_cancelled()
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
                    self.tasks.spawn(timer(batch, delay_ms));
                    Receipt::Poll { cancelled: false }
                }
                Effect::Draw(id) => draw(id)?,
                Effect::Pending => self.receive().await?,
                Effect::Collect => Receipt::Usage(self.storage.responses.values().map(|r| r.usage).collect()),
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
        Ok(Receipt::Read(facts))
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
        let model = self.model.clone();
        let request = EmbeddingBatch {
            settings: model.settings.clone(),
            purpose: self.purpose,
            items,
            batch_index: batch.id,
            attempt: batch.attempt,
            bytes: batch.bytes,
            estimated_tokens: batch.estimated_tokens,
        };
        self.tasks.spawn(async move {
            let result = dispatch(model, request).await;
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
        let message = self
            .tasks
            .join_next()
            .await
            .ok_or_else(invalid)?
            .map_err(|error| EmbeddingError::Configuration(error.to_string()))?;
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

async fn dispatch(model: EmbeddingModel, request: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
    let _permit = match model.limiter {
        None => None,
        Some(limiter) => Some(
            limiter
                .acquire_owned()
                .await
                .map_err(|_| ProviderError::new("ABORTED", "embedding limiter closed"))?,
        ),
    };
    (model.dispatch)(request).await
}

fn draw(id: u32) -> Result<Receipt, EmbeddingError> {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_err(|e| EmbeddingError::Configuration(e.to_string()))?;
    Ok(Receipt::Drawn(
        id,
        f64::from(u32::from_ne_bytes(bytes)) / 4_294_967_296.0,
    ))
}

async fn timer(batch: u32, delay_ms: f64) -> Message {
    let start = Instant::now();
    tokio::time::sleep(Duration::from_secs_f64(delay_ms / 1000.0)).await;
    Message::Timer(Receipt::Waited {
        batch,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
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

use super::{
    super::{AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse, LogLevel, ReadChunk, Value},
    SyncEffects,
    queue::{Effect, Queue, Reply},
};
use serde::Deserialize;

pub struct BridgeHost {
    queue: Queue,
    sync: SyncEffects,
}

#[derive(Deserialize)]
struct ResponseHead {
    status: u16,
    headers: Vec<(String, String)>,
    body: bool,
}

impl BridgeHost {
    pub(super) fn new(queue: Queue, sync: SyncEffects) -> Self {
        Self { queue, sync }
    }

    /// Wait for the consumer to acknowledge delivery before proceeding.
    pub async fn emit(&self, value: Value, signal: &AbortSignal) -> Result<(), HostError> {
        self.request_json(Effect::Emit(value), signal).await.map(|_| ())
    }

    pub(crate) async fn emit_batch(&self, values: Vec<Value>, signal: &AbortSignal) -> Result<(), HostError> {
        self.request_json(Effect::EmitBatch(values), signal).await.map(|_| ())
    }

    pub async fn call_bytes(&self, callback: &str, signal: &AbortSignal) -> Result<Option<Vec<u8>>, HostError> {
        self.call_bytes_with(callback, Value::Null, signal).await
    }

    async fn request_json(&self, effect: Effect, signal: &AbortSignal) -> Result<(u32, Value), HostError> {
        match self.queue.request(effect, signal).await? {
            (id, Reply::Json(value)) => Ok((id, value)),
            _ => Err(HostError::Other("expected JSON effect completion".into())),
        }
    }
}

pub struct BridgeBody {
    id: u32,
    queue: Queue,
    signal: AbortSignal,
}

impl ByteStream for BridgeBody {
    async fn next_chunk_run(&mut self, max_empty: usize) -> Result<Option<ReadChunk>, HostError> {
        let (_, reply) = self
            .queue
            .request(
                Effect::ReadRun {
                    body: self.id,
                    max_empty,
                },
                &self.signal,
            )
            .await?;
        match reply {
            Reply::Redirect(status, _) => Err(HostError::Redirect(status)),
            Reply::Bytes(bytes) => Ok(bytes.map(ReadChunk::Bytes)),
            Reply::Json(count) => count
                .as_u64()
                .and_then(|count| usize::try_from(count).ok())
                .filter(|count| (1..=max_empty).contains(count))
                .map(|count| Some(ReadChunk::Empty(count)))
                .ok_or_else(|| HostError::Other("invalid empty response chunk run".into())),
        }
    }

    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        match self.queue.request(Effect::Read { body: self.id }, &self.signal).await? {
            (_, Reply::Bytes(bytes)) => Ok(bytes),
            _ => Err(HostError::Other("expected byte effect completion".into())),
        }
    }
}

impl Drop for BridgeBody {
    fn drop(&mut self) {
        self.queue.drop_body(self.id);
    }
}

impl Host for BridgeHost {
    type Body = Option<BridgeBody>;

    async fn fetch(&self, request: HttpRequest, signal: &AbortSignal) -> Result<HttpResponse<Self::Body>, HostError> {
        self.fetch_with_evidence(request, signal, &mut None).await
    }

    async fn fetch_with_evidence(
        &self,
        request: HttpRequest,
        signal: &AbortSignal,
        rejected_id: &mut Option<String>,
    ) -> Result<HttpResponse<Self::Body>, HostError> {
        let (id, reply) = self.queue.fetch(request, signal).await?;
        if let Reply::Redirect(status, id) = reply {
            *rejected_id = id;
            return Err(HostError::Redirect(status));
        }
        // Own the JS body before decoding metadata so a malformed completion releases it.
        let body = BridgeBody {
            id,
            queue: self.queue.clone(),
            signal: signal.clone(),
        };
        let Reply::Json(value) = reply else {
            return Err(HostError::Other("expected JSON fetch completion".into()));
        };
        let head: ResponseHead = serde_json::from_value(value).map_err(|error| HostError::Other(error.to_string()))?;
        Ok(HttpResponse {
            status: head.status,
            headers: head.headers,
            body: head.body.then_some(body),
        })
    }

    async fn sleep(&self, ms: u64, signal: &AbortSignal) -> Result<(), HostError> {
        self.request_json(Effect::Sleep { ms }, signal).await.map(|_| ())
    }

    fn now_ms(&self) -> f64 {
        (self.sync.now)()
    }

    fn monotonic_ms(&self) -> f64 {
        (self.sync.monotonic)()
    }

    fn random_bytes(&self, output: &mut [u8]) -> Result<(), HostError> {
        (self.sync.random)(output)
    }

    async fn call(&self, callback: &str, value: Value, signal: &AbortSignal) -> Result<Value, HostError> {
        self.request_json(
            Effect::Call {
                callback: callback.into(),
                value,
            },
            signal,
        )
        .await
        .map(|(_, value)| value)
    }

    fn log(&self, level: LogLevel, message: &str) {
        (self.sync.log)(level, message);
    }

    async fn call_bytes_with(
        &self,
        callback: &str,
        payload: Value,
        signal: &AbortSignal,
    ) -> Result<Option<Vec<u8>>, HostError> {
        match self
            .queue
            .request(
                Effect::CallBytes {
                    callback: callback.into(),
                    value: payload,
                },
                signal,
            )
            .await?
        {
            (_, Reply::Bytes(bytes)) => Ok(bytes),
            _ => Err(HostError::Other("expected byte effect completion".into())),
        }
    }
}

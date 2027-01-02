mod codec;
mod usage;

pub(super) use codec::Codec;

use crate::{
    http::{SseEvent, SseStream, sse_response},
    io::{AbortSignal, ByteStream, Host, HostError, HttpResponse},
    run_engine::AttemptStatus,
};
use serde_json::{Value, json};

use super::{
    Emission,
    failure::{self, error, header},
    limit_error,
    logs::ResponseLog,
    session::{Endpoint, Session},
};
use usage::plain_output;

use crate::service_reply::response_body;

pub(super) async fn json_response<H: Host>(
    session: &mut Session<'_, H>,
    endpoint: Endpoint,
    response: HttpResponse<H::Body>,
    signal: &AbortSignal,
) -> Result<Value, Value> {
    let text = read_json_body(&session.request, &endpoint, response, signal).await?;
    let fallback = || format!("{} request to {} failed", session.request.display_name, endpoint.origin);
    let (field, parsed) = response_body(&text, session.portable).map_err(|_| {
        let mut failure = error(
            "MALFORMED_RESPONSE",
            format!("{} response body is not valid JSON", session.request.display_name),
        );
        crate::provider_http::put(&mut failure, "syntaxInput", json!(text));
        failure
    })?;
    let mut payload = json!({
        "body": null, "url": endpoint.url, "origin": endpoint.origin, "status": session.evidence.http_status,
        "requestLogId": session.log_id,
        "providerRequestId": session.evidence.provider_request_id, "attemptId": session.attempt_id
    });
    crate::provider_http::put(&mut payload, field, parsed);
    if session.portable {
        session.evidence.status = AttemptStatus::Success;
        return Ok(payload);
    }
    let result = signal
        .race(session.host.call("decodeJson", payload, signal))
        .await
        .map_err(|error| failure::host_failure(error, fallback()))?;
    session.evidence.status = AttemptStatus::Success;
    if let Some(usage) = result.get("reported") {
        session.evidence.reported = Some(usage.clone());
        session.evidence.usage_final = result
            .get("usageFinal")
            .and_then(Value::as_bool)
            .filter(|final_usage| !final_usage);
    }
    Ok(Value::Null)
}

pub(super) async fn raw_response(
    session: &mut Session<'_, impl Host>,
    endpoint: Endpoint,
    signal: &AbortSignal,
    mut emit: impl AsyncFnMut(Emission, &AbortSignal) -> Result<(), HostError>,
) -> Result<(), Value> {
    let mut start = json!({
        "url": endpoint.url, "origin": endpoint.origin, "requestLogId": session.log_id,
        "providerRequestId": session.evidence.provider_request_id, "attemptId": session.attempt_id,
    });
    let fallback = || format!("{} request to {} failed", session.request.display_name, endpoint.origin);
    loop {
        let reply = signal
            .race(session.host.call("decodeRaw", start.take(), signal))
            .await
            .map_err(|error| failure::host_failure(error, fallback()))?;
        if let Some(reported) = reply.get("reported") {
            session.evidence.reported = Some(reported.clone());
            session.evidence.usage_final = reply.get("usageFinal").and_then(Value::as_bool).filter(|value| !value);
        }
        if let Some(status) = reply.get("status").and_then(Value::as_str) {
            session.evidence.status = match status {
                "success" => AttemptStatus::Success,
                "aborted" => AttemptStatus::Aborted,
                "error" => AttemptStatus::Error,
                _ => AttemptStatus::Unknown,
            };
        }
        if let Some(error) = reply.get("failure") {
            session.evidence.failure(error);
        }
        if reply.get("done").and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        emit(Emission::Chunk(Value::Null), signal)
            .await
            .map_err(|error| failure::host_failure(error, fallback()))?;
    }
}

async fn read_json_body(
    request: &super::Request,
    endpoint: &Endpoint,
    response: HttpResponse<impl ByteStream>,
    signal: &AbortSignal,
) -> Result<String, Value> {
    let HttpResponse { headers, mut body, .. } = response;
    let limits = &request.limits;
    let name = &request.display_name;
    if !header(&headers, "content-type")
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    {
        return Err(error(
            "HTTP_JSON_MEDIA_TYPE_INVALID",
            format!("{name} response is not application/json"),
        ));
    }
    if !body.is_present() {
        return Err(error("MALFORMED_RESPONSE", format!("{name} returned no response body")));
    }
    if header(&headers, "content-length").is_some_and(|value| {
        !value.is_empty()
            && value.bytes().all(|byte| byte.is_ascii_digit())
            && value
                .parse::<usize>()
                .map_or(true, |length| length > limits.max_response_bytes)
    }) {
        return Err(limit_error(name, limits.max_response_bytes, "byte"));
    }
    let fallback = || format!("{name} request to {} failed", endpoint.origin);
    let mut bytes = Vec::new();
    let mut chunks = 0;
    while let Some(chunk) = signal
        .race(body.next_chunk())
        .await
        .map_err(|error| failure::host_failure(error, fallback()))?
    {
        chunks += 1;
        if chunks > limits.max_response_chunks {
            return Err(limit_error(name, limits.max_response_chunks, "chunk"));
        }
        if chunk.len() > limits.max_response_bytes.saturating_sub(bytes.len()) {
            return Err(limit_error(name, limits.max_response_bytes, "byte"));
        }
        bytes.extend(chunk);
    }
    Ok(failure::text(&bytes))
}

pub(super) async fn stream<H: Host>(
    session: &mut Session<'_, H>,
    (endpoint, response): (&Endpoint, HttpResponse<H::Body>),
    signal: &AbortSignal,
    emit: impl AsyncFnMut(Emission, &AbortSignal) -> Result<(), HostError>,
) -> Result<(), Value> {
    let failed = format!("{} request to {} failed", session.request.display_name, endpoint.origin);
    let mut limits = session.request.limits.clone();
    limits.display_name.clone_from(&session.request.display_name);
    let log = session
        .request
        .log_response
        .then(|| ResponseLog::new(&response.headers));
    let mut events =
        sse_response(session.host, response, limits, signal).map_err(|error| sse_failure(error, &failed))?;
    if session.attempt_bounds_idle() {
        events.use_session_deadline();
    }
    session.response_log = log;
    let mut output = Output::new(session.request.display_name.clone(), signal, emit);
    if let Some(codec) = &session.request.codec {
        let mut translator = codec.translator(&session.request)?;
        while let Some(frame) = next_event(&mut events, &mut session.response_log, &failed).await? {
            let mut translated = translate_packet(session, &mut translator, &mut events, frame);
            output.packet(session, &mut events, &mut translated).await?;
            if let Some(error) = translated.error {
                return Err(error);
            }
            if translated.terminal {
                break;
            }
        }
        let last = translator.finish()?;
        let delivery = session.has_delivery();
        return events
            .deliver(delivery, async {
                output.push_many(session, last).await?;
                output.end(session).await
            })
            .await
            .map_err(|error| sse_failure(error, &failed))?;
    }
    output.translate(session, &mut events, failed).await?;
    output.end(session).await
}

// A translator with host effects or a live response log must stop at each frame.
// Pure built-ins can consume the rest of a byte packet before yielding its chunks.
fn translate_packet<H: Host>(
    session: &Session<'_, H>,
    translator: &mut codec::Translator,
    events: &mut SseStream<'_, H>,
    frame: SseEvent,
) -> codec::Translation {
    let mut packet = translator.push(session.host, frame);
    if !session.request.batch_emits || session.response_log.is_some() || translator.requires_individual_events() {
        return packet;
    }
    while !packet.terminal && packet.error.is_none() {
        let Some(frame) = events.buffered_event() else { break };
        let next = translator.push(session.host, frame);
        packet.chunks.extend(next.chunks);
        packet.terminal = next.terminal;
        packet.error = next.error;
    }
    packet
}

async fn next_event<H: Host>(
    events: &mut SseStream<'_, H>,
    log: &mut Option<ResponseLog>,
    failed: &str,
) -> Result<Option<SseEvent>, Value> {
    let frame = events.next_event().await.map_err(|error| sse_failure(error, failed))?;
    if let Some(log) = log
        && let Some(frame) = &frame
    {
        log.frames.push(frame.clone());
    }
    Ok(frame)
}

/// The text of a host error is for the engine alone. It names a retained value.
fn sse_failure(failure: crate::http::SseError, failed: &str) -> Value {
    if let Some(cause) = failure.host_error {
        return failure::host_failure(cause, failed.to_owned());
    }
    error(&failure.code, failure.message.into_string())
}

struct Output<'a, Emit> {
    signal: &'a AbortSignal,
    emit: Emit,
    finish: Option<Value>,
    display_name: String,
}

impl<'a, Emit> Output<'a, Emit>
where
    Emit: AsyncFnMut(Emission, &AbortSignal) -> Result<(), HostError>,
{
    fn new(display_name: String, signal: &'a AbortSignal, emit: Emit) -> Self {
        Self {
            finish: None,
            signal,
            emit,
            display_name,
        }
    }

    async fn packet<H: Host>(
        &mut self,
        session: &mut Session<'_, H>,
        events: &mut SseStream<'_, H>,
        packet: &mut codec::Translation,
    ) -> Result<(), Value> {
        let chunks = std::mem::take(&mut packet.chunks);
        if session.schedule_reads
            && session.request.batch_emits
            && session.response_log.is_none()
            && self.finish.is_none()
            && !packet.terminal
            && packet.error.is_none()
            && !chunks.is_empty()
            && chunks.iter().all(plain_output)
            && let Some(schedule) = events.schedule_read()
        {
            return self.emit_chunks(Emission::BeforeRead(chunks, schedule)).await;
        }
        if chunks.is_empty() {
            return Ok(());
        }
        events
            .deliver(session.has_delivery(), self.push_many(session, chunks))
            .await
            .map_err(|failure| sse_failure(failure, &self.display_name))?
    }

    async fn translate<H: Host>(
        &mut self,
        session: &mut Session<'_, H>,
        events: &mut SseStream<'_, H>,
        failed: String,
    ) -> Result<(), Value> {
        let signal = self.signal;
        let mut frame = Value::Null;
        loop {
            let pending = signal.race(session.host.call("translate", frame, signal));
            let pulled = match session.race_idle(pending, signal).await? {
                Ok(value) => value,
                Err(error) => return Err(failure::host_failure(error, failed)),
            };
            if pulled.get("done").and_then(Value::as_bool) == Some(true) {
                break;
            }
            frame = if pulled.get("read").and_then(Value::as_bool) == Some(true) {
                json!({"event": next_event(events, &mut session.response_log, &failed).await?})
            } else if let Some(chunk) = pulled.get("chunk") {
                self.push(session, chunk.clone()).await?;
                Value::Null
            } else {
                return Err(error("MALFORMED_RESPONSE", "invalid provider translator reply"));
            };
        }
        Ok(())
    }

    async fn push_many(&mut self, session: &mut Session<'_, impl Host>, chunks: Vec<Value>) -> Result<(), Value> {
        let chunks = usage::prepare(session, chunks);
        if !session.request.batch_emits || chunks.len() < 2 {
            for chunk in chunks {
                self.push(session, chunk).await?;
            }
            return Ok(());
        }

        let mut pending = Vec::new();
        for chunk in chunks {
            // Do not publish a usage or finish ahead of earlier rows.
            if self.finish.is_some() || !plain_output(&chunk) {
                self.flush_batch(&mut pending).await?;
                self.push(session, chunk).await?;
            } else {
                pending.push(chunk);
            }
        }
        self.flush_batch(&mut pending).await
    }

    async fn flush_batch(&mut self, pending: &mut Vec<Value>) -> Result<(), Value> {
        let chunk = match pending.len() {
            0 => return Ok(()),
            1 => Emission::Chunk(pending.pop().unwrap_or_default()),
            _ => Emission::Batch(std::mem::take(pending)),
        };
        self.emit_chunks(chunk).await
    }

    async fn emit_chunks(&mut self, chunks: Emission) -> Result<(), Value> {
        (self.emit)(chunks, self.signal)
            .await
            .map_err(|error| failure::host_failure(error, format!("{} stream failed", self.display_name)))
    }

    async fn push(&mut self, session: &mut Session<'_, impl Host>, chunk: Value) -> Result<(), Value> {
        if self.finish.is_some() {
            return Err(error(
                "MALFORMED_RESPONSE",
                format!(
                    "{} protocol emitted output after its terminal finish",
                    self.display_name
                ),
            ));
        }
        if chunk.get("type").and_then(Value::as_str) == Some("finish") {
            self.finish = Some(chunk);
            return Ok(());
        }
        if let Some(chunk) = usage::account(session, chunk) {
            self.emit_chunks(Emission::Chunk(chunk)).await?;
        }
        Ok(())
    }

    async fn end(mut self, session: &mut Session<'_, impl Host>) -> Result<(), Value> {
        let finish = self.finish.take().ok_or_else(|| {
            error(
                "STREAM_CLOSED",
                format!("{} response ended before a terminal finish", self.display_name),
            )
        })?;
        if let Some(reason) = finish.get("reason") {
            session.evidence.status = match reason.get("kind").and_then(Value::as_str) {
                Some("error") => AttemptStatus::Error,
                Some("aborted") => AttemptStatus::Aborted,
                _ => AttemptStatus::Success,
            };
            if let Some(failure) = reason.get("failure") {
                session.evidence.failure(failure);
            }
        }
        self.emit_chunks(Emission::Chunk(finish)).await
    }
}

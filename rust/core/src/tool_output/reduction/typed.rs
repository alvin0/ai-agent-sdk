//! Extractive proposals are untrusted until every selected line has been verified.
use super::{
    EvidenceReason, Log, SYSTEM, check_output, checked_prompt, diagnostics, valid_input, valid_limit, verify_lines,
};
use crate::run_engine::agent::{Cancel, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::Future;

/// The authoritative verdict of the log producer. Use Unknown if the command supplied none.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EvidenceStatus {
    /// The command succeeded.
    Pass,
    /// The command failed.
    Fail,
    /// The command supplied no verdict.
    Unknown,
}

impl EvidenceStatus {
    fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Unknown => "unknown",
        }
    }
}

/// Facts supplied to an evidence reducer.
#[derive(Clone)]
pub struct EvidenceInput {
    /// Original log. Splitting on LF preserves all other characters.
    pub text: String,
    /// Authoritative command verdict.
    pub status: EvidenceStatus,
    /// Extra one-based lines to preserve in addition to diagnostics. Empty by default.
    pub required_lines: Vec<u32>,
    /// Cancellation shared with the application.
    pub cancel: Cancel,
}

/// A proposed verbatim excerpt of one line.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EvidenceLine {
    /// One-based position in the original log.
    #[serde(deserialize_with = "line_number")]
    pub line: u32,
    /// Exact text without the LF separator.
    pub text: String,
}

// JavaScript also accepts integral numeric tokens written with a decimal point or exponent.
fn line_number<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<u32, D::Error> {
    let n = serde_json::Number::deserialize(reader)?;
    if let Some(key) = n.as_u64() {
        return u32::try_from(key).map_err(serde::de::Error::custom);
    }
    let number = n.as_f64().ok_or_else(|| serde::de::Error::custom("invalid line"))?;
    number.to_string().parse().map_err(serde::de::Error::custom)
}

/// A candidate selection. Only verified reductions may replace the original log.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ProposedEvidence {
    /// Must match the original verdict.
    pub status: EvidenceStatus,
    /// Strictly increasing list of source lines.
    pub lines: Vec<EvidenceLine>,
}

/// An unverified answer. Raw model fields are inspected in verifier order.
pub struct EvidenceReply(Source);
enum Source {
    Application(ProposedEvidence),
    Model(Value),
}

impl From<ProposedEvidence> for EvidenceReply {
    fn from(value: ProposedEvidence) -> Self {
        Self(Source::Application(value))
    }
}

impl EvidenceReply {
    /// Return a typed proposal for inspection. Invalid model fields yield None.
    pub fn proposal(self) -> Option<ProposedEvidence> {
        match self.0 {
            Source::Application(reply) => Some(reply),
            Source::Model(raw) => serde_json::from_value(raw).ok(),
        }
    }
}

/// A bound on model input and output measured as UTF-8 bytes.
#[derive(Clone, Copy)]
pub struct EvidenceModelLimits {
    /// Maximum for the log and for the numbered prompt. Defaults to 256 KiB.
    pub max_input_bytes: u32,
    /// Maximum generated JSON text. Defaults to 64 KiB.
    pub max_output_bytes: u32,
}

impl Default for EvidenceModelLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 256 * 1024,
            max_output_bytes: 64 * 1024,
        }
    }
}

/// A generation request. The host chooses the provider and model.
pub struct EvidenceRequest {
    /// Extraction protocol shared with the TypeScript binding.
    pub system: &'static str,
    /// Original log with line numbers and mandatory evidence.
    pub prompt: String,
    /// The caller's cancellation signal.
    pub cancel: Cancel,
}

impl EvidenceModelLimits {
    /// Reject zero byte limits before calling the model.
    pub fn validate(&self) -> Result<(), Error> {
        if [self.max_input_bytes, self.max_output_bytes]
            .into_iter()
            .all(|n| valid_limit(f64::from(n)))
        {
            return Ok(());
        }
        Err(Error::config(super::INVALID_LIMIT))
    }

    /// Build the same bounded prompt used by a JavaScript generator.
    pub fn request(&self, input: EvidenceInput) -> Result<EvidenceRequest, Error> {
        let prompt = checked_prompt(
            &Log::native(&input.text, input.status.name()),
            input.required_lines.into_iter().map(f64::from),
            u64::from(self.max_input_bytes),
        )
        .map_err(|err| Error::limit("EVIDENCE_INPUT", err.message))?;
        Ok(EvidenceRequest {
            system: SYSTEM,
            prompt,
            cancel: input.cancel,
        })
    }

    /// Check the output ceiling before parsing an untrusted selection.
    /// Reject a malformed envelope. Defer the individual claims until verification.
    pub fn parse(&self, text: &str) -> Result<EvidenceReply, Error> {
        check_output(
            u64::try_from(text.len()).unwrap_or(u64::MAX),
            u64::from(self.max_output_bytes),
        )
        .map_err(|err| Error::limit("EVIDENCE_OUTPUT", err.message))?;
        let invalid = || Error::host(super::INVALID_OUTPUT);
        let claim: Value = serde_json::from_str(text).map_err(|_| invalid())?;
        if claim.get("status").is_none() || claim.get("lines").is_none() {
            return Err(invalid());
        }
        Ok(EvidenceReply(Source::Model(claim)))
    }
}

/// Outcome of verifying an extractive proposal.
#[derive(Debug, Serialize)]
pub struct EvidenceReduction {
    /// Verified excerpt or the unchanged original log on any failure.
    pub text: String,
    /// True only when an exact selection saved space and retained all mandatory evidence.
    pub accepted: bool,
    /// Why verification succeeded or returned the original text.
    pub reason: EvidenceReason,
}

/// Return sorted, one-based diagnostic lines and their required surrounding context.
pub fn diagnostic_line_numbers(text: &str) -> Result<Vec<u32>, Error> {
    diagnostics(text).map_err(|err| Error::host(err.message))
}

/// Apply extra mandatory lines before requesting a proposal. Failed or cancelled calls retain the complete original.
pub async fn reduce_with<F, Fut>(mut input: EvidenceInput, required: &[u32], ask: F) -> EvidenceReduction
where
    F: FnOnce(EvidenceInput) -> Fut,
    Fut: Future<Output = Result<EvidenceReply, Error>>,
{
    input.required_lines.extend_from_slice(required);
    let outcome = verify_input(&input, ask).await;
    EvidenceReduction {
        accepted: outcome.reason == EvidenceReason::Verified,
        reason: outcome.reason,
        text: outcome.excerpt.unwrap_or(input.text),
    }
}

async fn verify_input<F, Fut>(input: &EvidenceInput, ask: F) -> super::Selection
where
    F: FnOnce(EvidenceInput) -> Fut,
    Fut: Future<Output = Result<EvidenceReply, Error>>,
{
    let status = input.status.name();
    let required = input.required_lines.iter().copied();
    if !valid_input(&input.text, status, required.clone().map(|n| Some(u64::from(n)))) {
        return EvidenceReason::Invalid.into();
    }
    if input.cancel.reason().is_some() {
        return EvidenceReason::ReducerFailed.into();
    }
    let Ok(candidate) = ask(input.clone()).await else {
        return EvidenceReason::ReducerFailed.into();
    };
    if input.cancel.reason().is_some() {
        return EvidenceReason::ReducerFailed.into();
    }
    let log = Log::native(&input.text, status);
    match candidate.0 {
        Source::Application(typed) => {
            let count = (input.status == typed.status).then_some(typed.lines.len());
            let mut lines = typed.lines.into_iter();
            verify_lines(log, count, required, |_| {
                Ok(lines.next().map(|line| (f64::from(line.line), line.text)))
            })
        }
        Source::Model(raw) => {
            let proposals = raw.get("lines").and_then(Value::as_array);
            let count = proposals
                .filter(|_| raw.get("status").and_then(Value::as_str) == Some(status))
                .map(Vec::len);
            verify_lines(log, count, required, |index| {
                let row = proposals
                    .and_then(|rows| rows.get(index))
                    .filter(|r| !r.is_null())
                    .ok_or_else(|| super::Fault::new("TypeError", super::INVALID_OUTPUT))?;
                Ok(row
                    .get("line")
                    .and_then(Value::as_f64)
                    .zip(row.get("text").and_then(Value::as_str).map(str::to_owned)))
            })
        }
    }
    .unwrap_or_else(|_| EvidenceReason::ReducerFailed.into())
}

impl<'a> Log<'a> {
    fn native(text: &'a str, status: &'a str) -> Self {
        Self {
            text,
            status,
            width: |s| (s.encode_utf16().count(), s.len()),
        }
    }
}

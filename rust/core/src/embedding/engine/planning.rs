use super::{Batch, Call, Effect, EmbeddingError, Measure, Phase, Ticket};
use crate::embedding::{EmbeddingBatchPlanner, default_token_estimate};

pub(super) struct Plans {
    pub pending: Vec<u32>,
    pub custom: bool,
    planner: EmbeddingBatchPlanner,
    cursor: usize,
    start: usize,
}

impl Plans {
    pub fn new(planner: EmbeddingBatchPlanner, custom: bool) -> Self {
        Self {
            pending: Vec::new(),
            custom,
            planner,
            cursor: 0,
            start: 0,
        }
    }

    fn measure(&self) -> Result<Effect, EmbeddingError> {
        let pending = self.pending.get(self.cursor..).ok_or_else(EmbeddingError::protocol)?;
        let credit = self.planner.credit();
        let mut remaining = credit.first().copied().unwrap_or(0.0) + 1.0;
        let indexes = pending
            .iter()
            .copied()
            .take_while(|_| {
                remaining -= 1.0;
                remaining >= 0.0
            })
            .collect();
        Ok(Effect::Measure(Measure {
            indexes,
            credit,
            empty: self.start == self.cursor,
        }))
    }

    fn close(&mut self, id: u32, boundary: bool) -> Result<Batch, EmbeddingError> {
        let end = self.cursor - usize::from(boundary);
        let indexes = self
            .pending
            .get(self.start..end)
            .ok_or_else(EmbeddingError::protocol)?
            .to_vec();
        self.start = end;
        let [estimated_tokens, bytes] = self.planner.totals(boundary);
        Ok(Batch {
            id,
            indexes,
            attempt: 1,
            estimated_tokens,
            bytes,
        })
    }
}

impl Call {
    pub(super) fn plan(&mut self) -> Result<Option<Effect>, EmbeddingError> {
        while let Some(&index) = self.plans.pending.get(self.plans.cursor) {
            if self.plans.custom {
                self.phase = Phase::Measuring;
                return self.plans.measure().map(Some);
            }
            let bytes = self.bytes(index)?;
            if self.offer(default_token_estimate(bytes), bytes) {
                return self.send(true).map(Some);
            }
        }
        if self.plans.start != self.plans.cursor {
            return self.send(false).map(Some);
        }
        Ok(None)
    }

    pub(super) fn measured(&mut self, rows: Vec<f64>) -> Result<Effect, EmbeddingError> {
        self.phase = Phase::Running;
        if self.cancelled || self.failure.is_some() {
            return self.poll(false);
        }
        if rows.is_empty() {
            return Err(EmbeddingError::protocol());
        }
        let mut boundary = false;
        for tokens in rows {
            if boundary {
                return Err(EmbeddingError::protocol());
            }
            let index = self
                .plans
                .pending
                .get(self.plans.cursor)
                .ok_or_else(EmbeddingError::protocol)?;
            boundary = self.offer(tokens, self.bytes(*index)?);
        }
        if boundary { self.send(true) } else { self.poll(false) }
    }

    fn bytes(&self, index: u32) -> Result<f64, EmbeddingError> {
        let position = usize::try_from(index).map_err(|_| EmbeddingError::protocol())?;
        self.inputs
            .get(position)
            .map(|i| f64::from(i.bytes))
            .ok_or_else(EmbeddingError::protocol)
    }

    fn offer(&mut self, tokens: f64, bytes: f64) -> bool {
        self.plans.cursor += 1;
        self.plans.planner.offer(tokens, bytes)
    }

    fn send(&mut self, boundary: bool) -> Result<Effect, EmbeddingError> {
        let id = u32::try_from(self.report.batches.len()).map_err(|_| EmbeddingError::protocol())?;
        let batch = self.plans.close(id, boundary)?;
        self.report.batches.push(batch.clone());
        self.report.truncated.push(Vec::new());
        self.tickets.insert(id, Ticket::Sending);
        Ok(Effect::Send(batch))
    }
}

use super::CacheFacts;
use super::validation;
use crate::embedding::request;

impl Call {
    pub(super) fn start(&mut self) -> Result<Effect, EmbeddingError> {
        if let Some(limit) = self
            .settings
            .max_input_tokens
            .filter(|n| request::token_limit_applies(*n))
        {
            if self.plans.custom {
                self.phase = Phase::Lengths;
                return Ok(Effect::CheckLengths);
            }
            validation::lengths(
                limit,
                self.inputs.iter().map(|i| default_token_estimate(f64::from(i.bytes))),
            )?;
        }
        self.read()
    }

    pub(super) fn checked(&mut self, rows: Vec<f64>) -> Result<Effect, EmbeddingError> {
        if rows.len() != self.inputs.len() {
            return Err(EmbeddingError::protocol());
        }
        let limit = self.settings.max_input_tokens.ok_or_else(EmbeddingError::protocol)?;
        validation::lengths(limit, rows.into_iter())?;
        self.read()
    }

    pub(super) fn read(&mut self) -> Result<Effect, EmbeddingError> {
        if let Some(scope) = &self.settings.cache_scope {
            self.phase = Phase::Reads;
            let keys = self
                .inputs
                .iter_mut()
                .map(|input| {
                    let parts = std::mem::take(&mut input.parts);
                    self.settings.profile.cache_key(scope, self.purpose, &parts)
                })
                .collect();
            return Ok(Effect::Read(keys));
        }
        self.phase = Phase::Running;
        self.plans
            .pending
            .extend((0..).zip(&self.inputs).map(|(index, _)| index));
        self.poll(false)
    }

    pub(super) fn partition(
        &mut self,
        rows: Vec<Option<CacheFacts>>,
        cancelled: bool,
    ) -> Result<Effect, EmbeddingError> {
        if rows.len() != self.inputs.len() {
            return Err(EmbeddingError::protocol());
        }
        for (index, (slot, candidate)) in (0..).zip(self.report.sources.iter_mut().zip(rows)) {
            if candidate.is_some_and(|c| c.space == self.space && c.vector.cacheable(self.settings.profile.dimensions))
            {
                *slot = Some(super::Source::Cache(index));
                self.cache_hits += 1;
            } else {
                self.plans.pending.push(index);
            }
        }
        self.phase = Phase::Running;
        self.poll(cancelled)
    }
}

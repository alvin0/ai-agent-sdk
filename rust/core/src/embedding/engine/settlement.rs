use super::{
    Batch, Call, Cancellation, Effect, EmbeddingError, ProviderError, Recovery, Source, Ticket, VectorFacts, indexes,
    validation::number, vectors,
};

fn position(id: u32) -> Result<usize, EmbeddingError> {
    usize::try_from(id).map_err(|_| EmbeddingError::protocol())
}

impl Call {
    pub(super) fn require(&self, id: u32, ticket: Ticket) -> Result<(), EmbeddingError> {
        if self.tickets.get(&id) == Some(&ticket) {
            Ok(())
        } else {
            Err(EmbeddingError::protocol())
        }
    }

    fn batch(&self, id: u32) -> Result<&Batch, EmbeddingError> {
        self.report
            .batches
            .get(position(id)?)
            .ok_or_else(EmbeddingError::protocol)
    }

    pub(super) fn accept(&mut self, id: u32, rows: Vec<VectorFacts>) -> Result<Effect, EmbeddingError> {
        self.require(id, Ticket::Sending)?;
        if let Err(error) = self.validate_batch(id, &rows) {
            return self.end(id, Some(error));
        }
        for (offset, row) in (0..).zip(rows) {
            let index = position(number(row.index)?)?;
            let slot = self
                .report
                .sources
                .get_mut(index)
                .ok_or_else(EmbeddingError::protocol)?;
            *slot = Some(Source::Provider(id, offset));
        }
        if self.settings.cache_scope.is_some() {
            self.tickets.insert(id, Ticket::Writing);
            return Ok(Effect::Write(id));
        }
        self.end(id, None)
    }

    fn validate_batch(&mut self, id: u32, rows: &[VectorFacts]) -> Result<(), EmbeddingError> {
        let batch = self.batch(id)?;
        let expected = batch.indexes.iter().copied().map(f64::from).collect::<Vec<_>>();
        let actual = rows.iter().map(|row| row.index).collect::<Vec<_>>();
        indexes(&expected, &actual)?;
        let truncated = vectors(rows, self.settings.dimensions, self.settings.truncation)?;
        *self
            .report
            .truncated
            .get_mut(position(id)?)
            .ok_or_else(EmbeddingError::protocol)? = truncated;
        Ok(())
    }

    pub(super) fn skipped(&mut self, id: u32) -> Result<Effect, EmbeddingError> {
        self.require(id, Ticket::Sending)?;
        let batch = self.batch(id)?;
        if batch.attempt == 1 {
            self.tickets.remove(&id);
            return self.poll(true);
        }
        // The failed sends were billed. The host has an open batch to settle,
        // but the retry itself never entered the provider.
        let reason = Cancellation::Dispatch(batch.indexes.clone());
        let sent = batch.attempt.saturating_sub(1);
        self.finish_ticket(id, sent, Some(EmbeddingError::Cancelled(reason)))
    }

    pub(super) fn end(&mut self, id: u32, error: Option<EmbeddingError>) -> Result<Effect, EmbeddingError> {
        self.finish_ticket(id, self.batch(id)?.attempt, error)
    }

    fn finish_ticket(&mut self, id: u32, sent: u32, error: Option<EmbeddingError>) -> Result<Effect, EmbeddingError> {
        self.tickets.remove(&id).ok_or_else(EmbeddingError::protocol)?;
        self.attempts = self.attempts.saturating_add(sent);
        if let Some(error) = &error {
            self.failure.get_or_insert_with(|| error.clone());
        }
        Ok(Effect::End(id, error))
    }

    pub(super) fn recover(
        &mut self,
        id: u32,
        mut failure: ProviderError,
        cancelled: bool,
    ) -> Result<Effect, EmbeddingError> {
        self.require(id, Ticket::Sending)?;
        let batch = self.batch(id)?;
        match self.settings.retry.recover(&mut failure, batch.attempt, cancelled) {
            Recovery::Stop => {
                if failure.item_indexes.is_empty() {
                    failure.item_indexes.clone_from(&batch.indexes);
                }
                self.end(id, Some(EmbeddingError::Provider(failure)))
            }
            Recovery::Sample => {
                self.tickets.insert(id, Ticket::Drawing);
                Ok(Effect::Draw(id))
            }
            Recovery::Wait(delay) => self.wait(id, delay),
        }
    }

    pub(super) fn drawn(&mut self, id: u32, draw: f64) -> Result<Effect, EmbeddingError> {
        self.require(id, Ticket::Drawing)?;
        let attempt = f64::from(self.batch(id)?.attempt);
        let delay = self
            .settings
            .retry
            .backoff
            .delay(attempt, draw)
            .map_err(|_| EmbeddingError::protocol())?;
        self.wait(id, delay)
    }

    fn wait(&mut self, id: u32, delay_ms: f64) -> Result<Effect, EmbeddingError> {
        self.tickets.insert(id, Ticket::Waiting);
        Ok(Effect::Wait {
            batch: id,
            delay_ms,
            attempt: self.batch(id)?.attempt,
        })
    }

    pub(super) fn waited(&mut self, id: u32, elapsed_ms: f64, cancelled: bool) -> Result<Effect, EmbeddingError> {
        self.require(id, Ticket::Waiting)?;
        self.waited_ms += elapsed_ms;
        if cancelled {
            let reason = Cancellation::Wait(self.batch(id)?.indexes.clone());
            return self.end(id, Some(EmbeddingError::Cancelled(reason)));
        }
        self.tickets.insert(id, Ticket::Sending);
        let batch = self
            .report
            .batches
            .get_mut(position(id)?)
            .ok_or_else(EmbeddingError::protocol)?;
        batch.attempt = batch.attempt.checked_add(1).ok_or_else(EmbeddingError::protocol)?;
        Ok(Effect::Send(batch.clone()))
    }
}

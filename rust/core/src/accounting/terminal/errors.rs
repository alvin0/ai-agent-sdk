use super::{Data, Field, Projection, ResultOf};
use std::collections::{HashMap, VecDeque};

type Candidates<V> = Vec<Option<(String, V)>>;

impl<D: Data> Projection<D> {
    pub(crate) fn project_errors(
        self,
        errors: Vec<D::Value>,
        calls: &[D::Value],
        (coverage, billed, limit): (&D::Value, &D::Value, f64),
    ) -> ResultOf<D> {
        let mut candidates = self.candidates(calls, coverage, billed)?;
        let mut by_code = HashMap::<_, VecDeque<_>>::new();
        for (index, row) in candidates.iter().enumerate() {
            if let Some((code, _)) = row {
                by_code.entry(code.clone()).or_default().push_back(index);
            }
        }
        let mut projected = Vec::with_capacity(errors.len());
        for raw in errors {
            self.0.object(&raw)?;
            let code = self.code_key(&self.0.own(&raw, "code", false)?);
            let found = by_code
                .get_mut(&code)
                .and_then(VecDeque::pop_front)
                .and_then(|index| candidates.get_mut(index))
                .and_then(Option::take);
            projected.push(match found {
                Some((_, value)) => value,
                None => self.generic_error(&raw, coverage, billed)?,
            });
        }
        let mut length = projected.iter().fold(0.0, |count, _| count + 1.0);
        for (_, value) in candidates.into_iter().flatten() {
            if length >= limit {
                break;
            }
            projected.push(value);
            length += 1.0;
        }
        self.0.array(projected)
    }

    fn code_key(self, value: &D::Value) -> String {
        self.0
            .text(&self.code(value))
            .unwrap_or_else(|| "OPERATION_FAILED".into())
    }

    fn candidates(
        self,
        calls: &[D::Value],
        coverage: &D::Value,
        billed: &D::Value,
    ) -> ResultOf<D, Candidates<D::Value>> {
        let d = self.0;
        let mut candidates = Vec::new();
        for call in calls {
            let attempts = d.loose_values(&d.get(call, "attempts")?)?;
            candidates.extend(
                self.candidate((call, call), ("model-call", attempts.last()), (coverage, billed))?
                    .map(Some),
            );
            for attempt in &attempts {
                let failure = ("provider-attempt", Some(attempt));
                candidates.extend(self.candidate((call, attempt), failure, (coverage, billed))?.map(Some));
            }
        }
        Ok(candidates)
    }

    fn candidate(
        self,
        (call, source): (&D::Value, &D::Value),
        failure: (&'static str, Option<&D::Value>),
        usage: (&D::Value, &D::Value),
    ) -> ResultOf<D, Option<(String, D::Value)>> {
        let d = self.0;
        if d.undefined(&d.get(source, "error")?) {
            return Ok(None);
        }
        self.provider_error((call, &d.get(source, "error")?), failure, usage)
            .map(Some)
    }

    fn provider_error(
        self,
        (call, error): (&D::Value, &D::Value),
        (stage, attempt): (&'static str, Option<&D::Value>),
        (coverage, billed): (&D::Value, &D::Value),
    ) -> ResultOf<D, (String, D::Value)> {
        let d = self.0;
        let code = self.code(&d.get(error, "code")?);
        let status = d.get(error, "status")?;
        let status = if self.valid_http(&status) {
            // The original projection reads a valid status once more.
            Some(d.get(error, "status")?)
        } else {
            self.attempt_field(attempt, "httpStatus")?
                .filter(|status| self.valid_http(status))
        };
        let provider = d.get(call, "providerFamily")?;
        let provider = if d.nullish(&provider) {
            d.get(call, "provider")?
        } else {
            provider
        };
        let mut fields = vec![
            ("code", code.clone()),
            ("stage", d.string(stage)),
            ("message", d.string("Provider operation failed")),
            ("provider", provider),
            ("route", d.get(call, "provider")?),
        ];
        fields.extend(
            self.repeated_attempt_field(attempt, "origin")?
                .map(|value| ("origin", value)),
        );
        fields.extend(status.map(|value| ("status", value)));
        fields.extend(
            self.repeated_attempt_field(attempt, "providerRequestId")?
                .map(|value| ("requestId", value)),
        );
        if !d.undefined(&d.get(error, "retryable")?) {
            fields.push(("retryable", d.get(error, "retryable")?));
        }
        let dispatch = self.attempt_field(attempt, "dispatchState")?;
        if dispatch.is_some() || !d.undefined(&d.get(call, "dispatchState")?) {
            let next = self.attempt_field(attempt, "dispatchState")?;
            let next = match next.filter(|value| !d.nullish(value)) {
                Some(value) => value,
                None => d.get(call, "dispatchState")?,
            };
            fields.push(("dispatchState", next));
        }
        self.append_coverage(&mut fields, coverage, billed);
        Ok((self.code_key(&code), d.record(fields)?))
    }

    fn attempt_field(self, attempt: Option<&D::Value>, key: &str) -> ResultOf<D, Option<D::Value>> {
        let d = self.0;
        attempt
            .filter(|value| !d.nullish(value))
            .map(|value| d.get(value, key))
            .transpose()
            .map(|value| value.filter(|value| !d.undefined(value)))
    }

    fn repeated_attempt_field(self, attempt: Option<&D::Value>, key: &str) -> ResultOf<D, Option<D::Value>> {
        match attempt {
            Some(source) if self.attempt_field(attempt, key)?.is_some() => self.0.get(source, key).map(Some),
            _ => Ok(None),
        }
    }

    fn generic_error(self, raw: &D::Value, coverage: &D::Value, billed: &D::Value) -> ResultOf<D> {
        let d = self.0;
        d.object(raw)?;
        let status = d.own(raw, "status", false)?;
        let retryable = d.own(raw, "retryable", false)?;
        let mut fields = vec![
            ("code", self.code(&d.own(raw, "code", false)?)),
            ("stage", d.string("agent-run")),
            ("message", d.string("Agent operation failed")),
        ];
        if self.valid_http(&status) {
            fields.push(("status", status));
        }
        if !d.undefined(&retryable) {
            fields.push(("retryable", self.validate(Field::Flag, retryable)?));
        }
        self.append_coverage(&mut fields, coverage, billed);
        d.record(fields)
    }

    fn valid_http(self, value: &D::Value) -> bool {
        self.0
            .number(value)
            .is_some_and(|n| n.fract() == 0.0 && (100.0..=599.0).contains(&n))
    }

    fn append_coverage(self, out: &mut Vec<(&str, D::Value)>, coverage: &D::Value, billed: &D::Value) {
        out.extend([
            ("usageCoverage", coverage.clone()),
            ("possiblyBilledAttemptsWithoutUsage", billed.clone()),
        ]);
    }
}

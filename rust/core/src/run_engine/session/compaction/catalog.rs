//! Only the latest primary model budget survives across standalone requests.
use super::{CompactionDecision, JournalLoan};
use crate::{
    composition::registry::metadata::{ModelDiscovery, ResolvedModelInfo},
    model_limits,
    run_engine::agent::RequestTemplate,
};

/// Budget of the latest external-journal request. Initially no model has been queried.
#[derive(Default)]
pub struct CompactionCatalog {
    latest: Option<(String, Option<[f64; 2]>)>,
}

impl CompactionDecision {
    pub(crate) fn budget_key<T>(provider: T, model: T, reserve: Option<T>, text: impl Fn(&str) -> T) -> [T; 5] {
        [
            provider,
            text("\0"),
            model,
            text("\0"),
            reserve.unwrap_or_else(|| text("")),
        ]
    }

    pub(crate) fn remember_budget(failed: bool, limited: bool) -> bool {
        !failed || limited
    }
}

pub(super) fn context(
    configured: Option<u32>,
    requested: Option<u32>,
    info: Option<&ResolvedModelInfo>,
) -> Option<[f64; 2]> {
    let Ok(capacity) = model_limits::selected_window(configured, || {
        Ok::<_, std::convert::Infallible>(info.and_then(|item| item.context.as_ref()).map(|c| c.context_window))
    });
    let window = f64::from(capacity?);
    let ceiling = info.and_then(|item| item.max_output_tokens).map(f64::from);
    let Ok(reserve) = model_limits::output_reserve(
        requested.map(f64::from),
        || {
            let default = info.and_then(|item| item.default_max_tokens).map(|requested| {
                model_limits::default_output(f64::from(requested), ceiling.unwrap_or(f64::INFINITY), window)
            });
            Ok::<_, std::convert::Infallible>(default.filter(|tokens| tokens.is_finite()))
        },
        || Ok((window, ceiling.unwrap_or_default())),
        std::convert::identity,
    );
    Some([window, reserve])
}

impl JournalLoan<'_> {
    /// Look up pressure limits before selection. Failed discovery is retried unless an
    /// explicit input limit already determines the threshold. No lookup for an empty prefix.
    pub async fn discover(
        &mut self,
        template: &RequestTemplate,
        catalog: &mut CompactionCatalog,
        resolve: impl FnOnce(String, String) -> ModelDiscovery<ResolvedModelInfo>,
    ) {
        let Some(policy) = &template.definition.compaction else {
            return;
        };
        if !self.state.can_compact() {
            return;
        }
        let provider = template.provider().to_owned();
        let model = template.model().to_owned();
        let reserve = template.output_limit();
        let key = CompactionDecision::budget_key(
            provider.clone(),
            model.clone(),
            reserve.map(|n| n.to_string()),
            str::to_owned,
        )
        .concat();
        if let Some((last, context)) = &catalog.latest
            && last == &key
        {
            self.context = *context;
            return;
        }
        let info = resolve(provider, model).await;
        let remember = CompactionDecision::remember_budget(info.is_err(), policy.max_input_tokens.is_some());
        self.context = info
            .ok()
            .and_then(|info| context(template.definition.context_window, reserve, Some(&info)));
        if remember {
            catalog.latest = Some((key, self.context));
        }
    }
}

impl super::Summarizing<'_> {
    pub(super) fn check_size(&self) -> Result<(), crate::run_engine::agent::Error> {
        if let Some(work) = &self.session.compaction
            && let Some(error) = work.request_error(work.request_bytes)?
        {
            return Err(crate::run_engine::agent::Error::model(error.code, error.message));
        }
        Ok(())
    }

    /// Cap this summary by the selected provider's advertised limits before opening the
    /// stream. Missing metadata leaves the configured limit in effect.
    pub fn admit_model(
        &mut self,
        request: &mut crate::run_engine::agent::ModelRequest,
        info: &ResolvedModelInfo,
    ) -> Result<(), crate::run_engine::agent::Error> {
        if let Some(limit) = request.max_tokens {
            let window = info.context.as_ref().map(|item| item.context_window);
            let tokens = super::selection::SummaryLimits::new(limit, info.max_output_tokens, window).maximum();
            request.max_tokens = Some(tokens);
            // Only the decimal maxTokens field can have changed since projection.
            if let Some(work) = &mut self.session.compaction {
                let saved = limit.max(1).ilog10().saturating_sub(tokens.max(1).ilog10());
                work.request_bytes = work
                    .request_bytes
                    .saturating_sub(usize::try_from(saved).unwrap_or_default());
            }
        }
        self.check_size()
    }
}

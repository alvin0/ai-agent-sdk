//! Perform the exact permission and denial callbacks selected by the scheduler.
use super::{Handlers, Pending, Requests, Task, ToolInterceptor, call};
use crate::core::run_engine::{
    Completion, SlotId,
    agent::{DenialNotice, PermissionReview},
};
use crate::{Error, PermissionDecision, PermissionDenied, PermissionRequest, ToolReview};
use std::future::Future;
use std::sync::Arc;

pub(in crate::agent) struct PermissionWork {
    pub(in crate::agent) slot: SlotId,
    pub(in crate::agent) review: PermissionReview,
    pub(in crate::agent) reply: Task<PermissionDecision>,
}

impl ToolInterceptor {
    /// Review an approval request. Omitted by default. Later policies may still veto a grant.
    /// Adding a permission handler makes calls exclusive unless `rewrites_arguments` says otherwise.
    pub fn permission<F, Fut>(mut self, handler: F) -> Self
    where
        F: Fn(PermissionRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = PermissionDecision> + Send + 'static,
    {
        self.permission = Some(Box::new(move |input| Box::pin(handler(input))));
        self
    }

    /// Observe refusals from a hook, interceptor or broker. Omitted by default.
    pub fn denied<F, Fut>(mut self, handler: F) -> Self
    where
        F: Fn(PermissionDenied) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.denied = Some(Arc::new(move |input| Box::pin(handler(input))));
        self
    }

    /// Identify calls whose arguments can change. Defaults to true when a permission handler is installed.
    pub fn rewrites_arguments<F>(mut self, handler: F) -> Self
    where
        F: Fn(&ToolReview) -> bool + Send + Sync + 'static,
    {
        self.rewrites = Some(Box::new(handler));
        self
    }
}

impl Handlers {
    pub(in crate::agent) fn rewrites_arguments(&self, call: &ToolReview) -> bool {
        self.interceptors.iter().any(|p| {
            crate::core::permission::rewrites_arguments(p.rewrites.as_ref().map(|f| f(call)), p.permission.is_some())
        })
    }
}

impl Requests {
    pub(super) fn permission(
        &self,
        handlers: &Handlers,
        slot: SlotId,
        review: PermissionReview,
    ) -> Result<Pending, Error> {
        let input = PermissionRequest {
            call: self.review(slot)?,
            reason: review.reason.clone(),
        };
        let reply = call(&handlers.registered(review.index)?.permission, input)?;
        Ok(Pending::Permission(PermissionWork { slot, review, reply }))
    }

    pub(super) fn denied(
        &self,
        handlers: &Handlers,
        slot: SlotId,
        notice: DenialNotice,
    ) -> Result<Task<Completion>, Error> {
        let input = PermissionDenied {
            call: self.review(slot)?,
            reason: notice.reason.clone(),
            by: notice.by,
        };
        let mut recipients = Vec::with_capacity(notice.handlers.len());
        for &index in &notice.handlers {
            recipients.push(
                handlers
                    .registered(index)?
                    .denied
                    .clone()
                    .ok_or_else(|| Error::host("missing denial handler"))?,
            );
        }
        Ok(Box::pin(async move {
            for notify in recipients {
                notify(input.clone()).await;
            }
            notice.delivered()
        }))
    }
}

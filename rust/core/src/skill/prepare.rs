//! Restore in input order, after checking every versioned owner and before the first request.
use crate::skill_activation::{SkillRestoreDecision, skill_restore_decision};
use std::future::Future;

pub(crate) struct Legacy {
    pub(crate) id: String,
    pub(crate) available: bool,
    pub(crate) owner: bool,
    pub(crate) resource: bool,
}

impl Legacy {
    fn reason(&self) -> Option<&'static str> {
        match skill_restore_decision(self.available, self.owner, self.resource) {
            SkillRestoreDecision::Restore => None,
            SkillRestoreDecision::Unavailable => Some("it is no longer available"),
            SkillRestoreDecision::OwnerChanged => Some("its provider or source changed"),
            SkillRestoreDecision::ResourceChanged => Some("its resource location changed"),
        }
    }
}

pub(crate) trait Port {
    type Error;
    fn count(&self) -> u64;
    fn catalog(&self) -> impl Future<Output = Result<bool, Self::Error>>;
    fn agent(&self) -> impl Future<Output = Result<String, Self::Error>>;
    fn reference(&self, index: u64) -> impl Future<Output = Result<bool, Self::Error>>;
    fn validate(&self, index: u64) -> impl Future<Output = Result<(), Self::Error>>;
    fn discover(&self) -> impl Future<Output = Result<(), Self::Error>>;
    fn restore(&self, index: u64) -> impl Future<Output = Result<(), Self::Error>>;
    fn facts(&self, index: u64) -> impl Future<Output = Result<Legacy, Self::Error>>;
    fn activate(&self, index: u64) -> impl Future<Output = Result<bool, Self::Error>>;
    fn clear(&self) -> impl Future<Output = Result<(), Self::Error>>;
    fn reject(&self, message: String) -> impl Future<Output = Result<(), Self::Error>>;

    async fn legacy(&self, index: u64) -> Result<(), Self::Error> {
        let facts = self.facts(index).await?;
        let id = &facts.id;
        if let Some(message) = facts.reason() {
            self.reject(format!("cannot restore activated skill '{id}'; {message}"))
                .await?;
        }
        if !self.activate(index).await? {
            self.reject(format!(
                "cannot restore activated skill '{id}'; its definition is unavailable"
            ))
            .await?;
        }
        Ok(())
    }

    async fn validate_owners(&self, count: u64) -> Result<(), Self::Error> {
        for index in 0..count {
            if self.reference(index).await? {
                self.validate(index).await?;
            }
        }
        Ok(())
    }

    async fn prepare(&self) -> Result<(), Self::Error> {
        let count = self.count();
        if !self.catalog().await? {
            if count > 0 {
                let id = self.agent().await?;
                self.reject(format!(
                    "agent '{id}' cannot restore activated skills without skill sources"
                ))
                .await?;
            }
            return Ok(());
        }
        self.validate_owners(count).await?;
        self.discover().await?;
        for index in 0..count {
            if self.reference(index).await? {
                self.restore(index).await?;
            } else {
                self.legacy(index).await?;
            }
        }
        if count != 0 {
            self.clear().await?;
        }
        Ok(())
    }
}

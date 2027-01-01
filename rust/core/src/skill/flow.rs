//! Typed effects of catalog lookups. Each call keeps its own selected revision,
//! definition and resource until publication, including when discovery overlaps it.
use crate::skill_activation::{ActivationTransition, skill_activation_transition};
use serde::Deserialize;

#[derive(Clone, Copy)]
pub(super) enum Action {
    CheckSignal,
    Discovered,
    NeedsDiscovery,
    Discover,
    Direct,
    LoadPlugin,
    ResolvePlugin,
    LoadLegacy,
    Select,
    SameRevision,
    Activate,
    ValidatePath,
    Active,
    Advertised,
    Embedded,
    ReadPlugin,
    ReadLegacy,
    ReferenceOwner,
    Invalid,
    Unavailable,
    LoadReference,
    ResolveReference,
    SameResource,
    Publish,
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Direct,
    Plugin,
    Legacy,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Resource {
    pub(super) has_direct: bool,
    pub(super) has_manifest: bool,
    pub(super) has_legacy_reader: bool,
    pub(super) runtime: bool,
    pub(super) has_runtime_reader: bool,
}

pub(super) fn changed(id: &str) -> String {
    format!("skill '{id}' changed while its instructions were loading; load it again")
}

pub(super) trait Port {
    type Error;
    fn id(&self) -> &str;
    fn fault(&self, class: &'static str, message: String) -> Self::Error;
    async fn step(&mut self, action: Action) -> Result<bool, Self::Error>;
    async fn entry(&mut self) -> Result<Kind, Self::Error>;
    async fn resource(&mut self) -> Result<Resource, Self::Error>;
    async fn loaded_id(&mut self) -> Result<Option<String>, Self::Error>;
    async fn load_selected(&mut self) -> Result<bool, Self::Error>;

    async fn ensure_discovered(&mut self) -> Result<(), Self::Error> {
        if !self.step(Action::Discovered).await? && self.step(Action::NeedsDiscovery).await? {
            self.step(Action::Discover).await?;
        }
        Ok(())
    }

    async fn load(&mut self) -> Result<(), Self::Error> {
        self.step(Action::CheckSignal).await?;
        self.ensure_discovered().await?;
        match self.entry().await? {
            Kind::Direct => {
                self.step(Action::Direct).await?;
            }
            Kind::Plugin => {
                if self.step(Action::LoadPlugin).await? {
                    self.step(Action::ResolvePlugin).await?;
                }
            }
            Kind::Legacy => {
                self.step(Action::LoadLegacy).await?;
            }
        }
        Ok(())
    }

    async fn activate(&mut self) -> Result<(), Self::Error> {
        self.ensure_discovered().await?;
        self.step(Action::Select).await?;
        let loaded = self.load_selected().await?;
        let matches = loaded && self.step(Action::SameRevision).await?;
        match skill_activation_transition(loaded, matches) {
            ActivationTransition::Unavailable => Ok(()),
            ActivationTransition::Changed => Err(self.fault("Error", changed(self.id()))),
            ActivationTransition::Activate => self.step(Action::Activate).await.map(|_| ()),
        }
    }

    async fn read(&mut self) -> Result<(), Self::Error> {
        self.step(Action::CheckSignal).await?;
        self.step(Action::ValidatePath).await?;
        if !self.step(Action::Active).await? {
            return Err(self.fault(
                "Error",
                format!("skill '{}' must be activated before reading resources", self.id()),
            ));
        }
        let entry = self.resource().await?;
        if !entry.has_direct && (!entry.has_manifest || !entry.has_legacy_reader) {
            self.load_selected().await?;
        }
        if let Some(id) = self.loaded_id().await?
            && id != self.id()
        {
            return Err(self.fault(
                "TypeError",
                format!("loaded skill '{id}' does not match '{}'", self.id()),
            ));
        }
        if !self.step(Action::Advertised).await? || self.step(Action::Embedded).await? {
            return Ok(());
        }
        if entry.runtime {
            if entry.has_runtime_reader {
                self.step(Action::ReadPlugin).await?;
            }
        } else {
            self.step(Action::ReadLegacy).await?;
        }
        Ok(())
    }

    async fn restore(&mut self) -> Result<(), Self::Error> {
        self.step(Action::CheckSignal).await?;
        if !self.step(Action::ReferenceOwner).await? {
            return self.step(Action::Invalid).await.map(|_| ());
        }
        if !self.step(Action::LoadReference).await? {
            return self.step(Action::Unavailable).await.map(|_| ());
        }
        self.step(Action::ResolveReference).await?;
        if !self.step(Action::SameResource).await? {
            return self.step(Action::Unavailable).await.map(|_| ());
        }
        self.step(Action::Publish).await.map(|_| ())
    }
}

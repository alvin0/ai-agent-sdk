use crate::{
    io::{AbortSignal, Host, HostError, Value},
    sandbox::grants,
};
use futures_util::future::try_join_all;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub(super) workspace_root: String,
    pub(super) network: String,
    pub(super) baseline: Value,
    pub(super) layers: Vec<grants::Entry>,
    pub(super) aliases: Vec<String>,
}

impl Profile {
    /// Resolve the SDK's ordered grants before compiling a kernel profile.
    pub fn plan(
        policy: Value,
        options: Value,
        aliases: Vec<String>,
        compare: &mut crate::sandbox::path::Collator<'_>,
    ) -> serde_json::Result<Self> {
        let network = policy
            .get("network")
            .and_then(Value::as_str)
            .unwrap_or("allow-all")
            .to_owned();
        let policy: grants::Policy = serde_json::from_value(policy)?;
        let baseline = policy.baseline.clone().unwrap_or_else(|| json!("read"));
        let workspace_root = policy.workspace_root.clone();
        let layers = grants::plan(policy, serde_json::from_value(options)?, compare)
            .into_iter()
            .map(|layer| layer.entry)
            .collect();
        Ok(Self {
            workspace_root,
            network,
            baseline,
            layers,
            aliases,
        })
    }
}

pub(crate) struct ProfileFs<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<'a, H: Host> ProfileFs<'a, H> {
    pub(crate) fn new(host: &'a H, signal: &'a AbortSignal) -> Self {
        Self { host, signal }
    }

    async fn call(&self, effect: &str, path: &str) -> Result<Value, HostError> {
        self.host
            .call(&format!("sandbox.profile.{effect}"), json!(path), self.signal)
            .await
    }

    pub(crate) async fn text(&self, effect: &str, path: &str) -> Result<String, HostError> {
        match self.call(effect, path).await? {
            Value::String(path) => Ok(path),
            _ => Err(HostError::Other(format!("Sandbox {effect} effect returned no path"))),
        }
    }

    pub(crate) async fn test(&self, effect: &str, path: &str) -> Result<bool, HostError> {
        Ok(self.call(effect, path).await? == true)
    }

    pub(crate) async fn realpath(&self, path: &str) -> Result<String, HostError> {
        self.text("realpath", path).await
    }

    pub(crate) async fn resolve_layers(&self, layers: Vec<grants::Entry>) -> Result<Vec<grants::Entry>, HostError> {
        try_join_all(layers.into_iter().map(|mut layer| async move {
            layer.path = self.realpath(&layer.path).await?;
            Ok(layer)
        }))
        .await
    }
}

pub fn network_enforcement(network: &str) -> &'static str {
    if network == "allow-all" { "none" } else { "full" }
}

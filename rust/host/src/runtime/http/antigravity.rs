//! Authenticate Cloud Code from the same grant that supplied the project id.
use super::{
    Antigravity, Error, HttpModel, Material, ModelProtocol, ModelRequest, Provider, ProviderCall, Url, effects::Effects,
};
use crate::{core::provider_http::call::Credential, login::AntigravityLogin};
use std::sync::Arc;

impl HttpModel {
    /// Use Antigravity Cloud Code with the same API root, client identity and
    /// project discovery as the stored login. Resolve credentials per model call.
    pub fn antigravity(config: Antigravity, login: Arc<AntigravityLogin>) -> Result<Self, Error> {
        let settings = config.configure(login.options())?;
        let url = Url::parse(&settings.endpoint()).map_err(|_| Error::config("Invalid Antigravity root"))?;
        let plan = Arc::new(settings.prepare()?);
        Self::connect(plan.protocol(), url, Some(plan), move || {
            let login = login.clone();
            async move {
                let file = login
                    .credentials()
                    .await
                    .map_err(|error| Error::model(error.code, error.message))?;
                Ok(Material::Project {
                    token: file.tokens.access_token,
                    project: file.project_id,
                })
            }
        })
    }
}

impl Provider {
    pub(super) async fn prepare(&self, request: ModelRequest, effects: &mut Effects) -> Result<ProviderCall, Error> {
        let url = self.target.to_string();
        let origin = self.target.origin().ascii_serialization();
        let protocol = match &self.protocol {
            super::Protocol::Known(protocol) => *protocol,
            super::Protocol::Custom(custom, auth) => {
                return ProviderCall::custom(custom.as_ref(), request, (url, origin), auth.clone());
            }
        };
        let Some(plan) = self.plan.as_ref() else {
            return ProviderCall::model(protocol, request, url, origin);
        };
        if protocol != ModelProtocol::Antigravity {
            return ProviderCall::named(plan, request, url, origin);
        }
        let Material::Project { token, project } = (self.credential)().await? else {
            return Err(Error::config("Antigravity requires a Cloud Code login"));
        };
        effects.preload(Credential::Bearer, &token)?;
        ProviderCall::antigravity(plan, request, (url, origin), (self.host.as_ref(), &project))
    }
}

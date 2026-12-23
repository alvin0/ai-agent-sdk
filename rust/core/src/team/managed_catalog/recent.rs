//! Teams of one application almost always share their options, so a new team
//! reuses the last catalog instead of building every schema again.
use super::{Catalog, Options};
use serde_json::Value;
use std::sync::{Arc, Mutex, PoisonError};

/// The last catalog built, with the inputs that decide its contents.
static RECENT: Mutex<Option<(Options, Value, Arc<Catalog>)>> = Mutex::new(None);

impl Catalog {
    pub(crate) fn shared(options: Options, roles: Value) -> Result<Arc<Self>, serde_json::Error> {
        let mut recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((known, names, catalog)) = &*recent
            && *known == options
            && *names == roles
        {
            return Ok(Arc::clone(catalog));
        }
        let catalog = Arc::new(Self::new(options, &roles)?);
        *recent = Some((options, roles, Arc::clone(&catalog)));
        Ok(catalog)
    }
}

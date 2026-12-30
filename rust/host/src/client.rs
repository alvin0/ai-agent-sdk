//! Share the system certificates across clients, never their connections or TLS session state.
pub(crate) mod worker;
use crate::core::io::HostError;
use reqwest::{Certificate, Client, redirect::Policy};
use std::sync::{Arc, Mutex};

type Roots = Arc<[Certificate]>;

fn build(roots: &[Certificate]) -> Result<Client, HostError> {
    let builder = Client::builder()
        .redirect(Policy::none())
        .tls_built_in_root_certs(false);
    roots
        .iter()
        .cloned()
        .fold(builder, reqwest::ClientBuilder::add_root_certificate)
        .build()
        .map_err(crate::network_error)
}

fn first_client(roots: &mut Vec<Certificate>) -> Result<Client, HostError> {
    let error = match build(roots) {
        Ok(client) => return Ok(client),
        Err(error) => error,
    };
    // reqwest validates DER at build time. Its native loader skips malformed entries in mixed stores.
    roots.retain(|root| build(std::slice::from_ref(root)).is_ok());
    if roots.is_empty() {
        return Err(error);
    }
    build(roots)
}

/// Build a fresh pool. Serialize only the initial read and validation of the system store.
pub(super) fn new() -> Result<Client, HostError> {
    static ROOTS: Mutex<Option<Roots>> = Mutex::new(None);
    let mut cached = ROOTS.lock().map_err(|_| HostError::Network("builder error".into()))?;
    if let Some(roots) = cached.clone() {
        drop(cached);
        return build(&roots);
    }
    let loaded = rustls_native_certs::load_native_certs();
    let mut roots = loaded
        .certs
        .iter()
        .filter_map(|der| Certificate::from_der(der).ok())
        .collect::<Vec<_>>();
    if roots.is_empty() && !loaded.certs.is_empty() {
        return Err(HostError::Network("builder error".into()));
    }
    let client = first_client(&mut roots)?;
    // An unreadable store with no certificates permits plain HTTP, but the next construction must retry.
    if !roots.is_empty() || loaded.errors.is_empty() {
        *cached = Some(roots.into());
    }
    Ok(client)
}

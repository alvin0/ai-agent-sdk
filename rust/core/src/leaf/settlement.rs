use crate::{
    io::{AbortSignal, Host, HostError, bridge::policy::Fault},
    runtime::close_adapter,
};

pub fn delay(milliseconds: f64) -> Result<f64, Fault> {
    if milliseconds.is_finite() && milliseconds > 0.0 {
        Ok(milliseconds)
    } else {
        Err(Fault::new(
            "RangeError",
            "settlement timeoutMs must be a positive finite number",
        ))
    }
}

/// Race one cooperative close effect against the host's deadline.
pub async fn wait(host: &impl Host, signal: &AbortSignal, milliseconds: u64) -> Result<bool, HostError> {
    close_adapter(host, signal, milliseconds).await
}

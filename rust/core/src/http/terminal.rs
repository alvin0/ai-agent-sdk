use super::SseError;

/// Terminal guard for translated protocol chunks. Pass an async pull callback
/// that returns each chunk with a flag indicating whether it is a finish.
pub struct TerminalFinish {
    display_name: String,
    closed: bool,
}

impl TerminalFinish {
    pub fn new(display_name: impl Into<String>) -> Self {
        Self {
            display_name: display_name.into(),
            closed: false,
        }
    }

    pub async fn next<T>(
        &mut self,
        mut pull: impl AsyncFnMut() -> Result<Option<(T, bool)>, SseError>,
    ) -> Result<Option<T>, SseError> {
        if self.closed {
            return Ok(None);
        }
        let result = self.read(&mut pull).await;
        self.closed = !matches!(result, Ok(Some((_, false))));
        result.map(|value| value.map(|(chunk, _)| chunk))
    }

    async fn read<T>(
        &self,
        pull: &mut impl AsyncFnMut() -> Result<Option<(T, bool)>, SseError>,
    ) -> Result<Option<(T, bool)>, SseError> {
        match pull().await? {
            Some((chunk, true)) => {
                if pull().await?.is_some() {
                    return Err(SseError::new(
                        "MALFORMED_RESPONSE",
                        format!(
                            "{} protocol emitted output after its terminal finish",
                            self.display_name
                        ),
                    ));
                }
                Ok(Some((chunk, true)))
            }
            Some(value) => Ok(Some(value)),
            None => Err(SseError::new(
                "STREAM_CLOSED",
                format!("{} response ended before a terminal finish", self.display_name),
            )),
        }
    }
}

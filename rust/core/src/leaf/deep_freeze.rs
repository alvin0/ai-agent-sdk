//! Walk nested host objects without recursing or retaining already settled frames.

struct Frame<Value, Key> {
    value: Value,
    keys: std::vec::IntoIter<Key>,
}

pub fn walk<Value, Key, Error>(
    root: Value,
    mut visit: impl FnMut(&Value) -> Result<Vec<Key>, Error>,
    mut read: impl FnMut(&Value, Key) -> Result<Value, Error>,
) -> Result<(), Error> {
    let mut frames = Vec::new();
    let mut current = Some(root);
    loop {
        if let Some(value) = current.take() {
            let keys = visit(&value)?;
            if !keys.is_empty() {
                frames.push(Frame {
                    value,
                    keys: keys.into_iter(),
                });
            }
        }
        let Some(frame) = frames.last_mut() else { return Ok(()) };
        if let Some(key) = frame.keys.next() {
            current = Some(read(&frame.value, key)?);
        }
        if frame.keys.len() == 0 {
            frames.pop();
        }
    }
}

//! Byte admission and allocation for the preferred MCP server's request body.

pub enum RequestChunk<T> {
    Done,
    Invalid,
    Bytes { length: f64, chunk: T },
}

pub struct RequestCopy {
    pub offset: f64,
    pub capacity: Option<f64>,
}

pub fn request_size_fits(bytes: f64, limit: f64) -> bool {
    bytes >= 0.0 && bytes.fract() == 0.0 && bytes <= limit
}

/// Read only through the first chunk that cannot be admitted. Hosts supply and
/// copy their own chunk representation, so borrowed platform buffers can stay
/// in the platform until copied into the bounded buffer.
pub async fn read_request_body<T, E>(
    limit: f64,
    mut read: impl AsyncFnMut() -> Result<RequestChunk<T>, E>,
    mut copy: impl FnMut(T, RequestCopy) -> Result<(), E>,
) -> Result<Option<f64>, E> {
    let mut bytes = 0.0;
    let mut capacity = 0.0_f64;
    loop {
        let (length, chunk) = match read().await? {
            RequestChunk::Done => return Ok(Some(bytes)),
            RequestChunk::Invalid => return Ok(None),
            RequestChunk::Bytes { length, chunk } => (length, chunk),
        };
        let next = bytes + length;
        if !request_size_fits(next, limit) {
            return Ok(None);
        }
        let expansion = (next > capacity).then(|| {
            capacity = limit.min(next.max(capacity * 2.0).max(1024.0));
            capacity
        });
        copy(
            chunk,
            RequestCopy {
                offset: bytes,
                capacity: expansion,
            },
        )?;
        bytes = next;
    }
}

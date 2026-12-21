/// Resource selectors refer to wall time, process count, memory, and CPU time.
pub const BREACH_ORDER: &[&str] = &["wall-clock", "processes", "memory", "cpu"];

/// Request presence, usage, and limit in that order for each candidate. A
/// getter can yield a new limit after the presence check.
pub fn decide<E>(any: bool, mut read: impl FnMut(u32) -> Result<f64, E>) -> Result<u32, E> {
    let order = if any { [0, 2, 1, 3] } else { [0, 1, 2, 3] };
    for fact in order {
        let base = fact * 3;
        if read(base)? != 0.0 && (any || read(base + 1)? > read(base + 2)?) {
            return Ok(fact + 1);
        }
    }
    Ok(0)
}

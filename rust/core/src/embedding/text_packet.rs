//! Length-prefixed JavaScript strings, preserving UTF-16 code units.

pub fn fields(mut words: &[u16]) -> impl Iterator<Item = Option<&[u16]>> {
    std::iter::from_fn(move || {
        if words.is_empty() {
            return None;
        }
        let field = take_field(words);
        words = field.map_or(&[], |(_, rest)| rest);
        Some(field.map(|(value, _)| value))
    })
}

fn take_field(words: &[u16]) -> Option<(&[u16], &[u16])> {
    let ([high, low], rest) = words.split_first_chunk::<2>()?;
    let length = (u32::from(*high) << 16) | u32::from(*low);
    rest.split_at_checked(usize::try_from(length).ok()?)
}

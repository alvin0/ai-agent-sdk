//! Typed request and reply buffers for the public history projection.
use super::{Replacement, ReplayRow};

#[derive(Debug, PartialEq, Eq)]
pub enum ReplayError {
    InvalidMetadata,
    InvalidNumber,
    IndexOverflow,
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidMetadata => "Invalid history projection metadata",
            Self::InvalidNumber => "invalid type: null, expected f64",
            Self::IndexOverflow => "History projection exceeds the index range",
        })
    }
}

impl std::error::Error for ReplayError {}

/// Project `prefix` plain messages numbered from one, then the encoded rows.
pub fn project_words(prefix: u32, words: impl IntoIterator<Item = f64>) -> Result<Vec<u32>, ReplayError> {
    let (prefix, rows) = decode(prefix, words)?;
    let positions = if prefix == 0 {
        super::project(&rows)
    } else if rows.is_empty() {
        return Ok((0..u32::try_from(prefix).map_err(|_| ReplayError::IndexOverflow)?).collect());
    } else if let Some(indexes) = super::dense::project_after(prefix, &rows) {
        indexes
    } else {
        let count = u32::try_from(prefix).map_err(|_| ReplayError::IndexOverflow)?;
        let expanded = (1..=count)
            .map(|seq| ReplayRow {
                seq: f64::from(seq),
                message: true,
                replacement: None,
            })
            .chain(rows)
            .collect::<Vec<_>>();
        super::project(&expanded)
    };
    positions
        .into_iter()
        .map(|index| u32::try_from(index).map_err(|_| ReplayError::IndexOverflow))
        .collect()
}

fn decode(prefix: u32, words: impl IntoIterator<Item = f64>) -> Result<(usize, Vec<ReplayRow>), ReplayError> {
    let mut prefix = usize::try_from(prefix).map_err(|_| ReplayError::IndexOverflow)?;
    let mut input = words.into_iter();
    let mut rows = Vec::new();
    while let Some(seq) = input.next() {
        let seq = number(Some(seq))?;
        let message = flag(input.next())?;
        let replacement = match input.next() {
            // Keep a consecutive prefix implicit until the first exceptional row.
            Some(0.0)
                if message
                    && rows.is_empty()
                    && seq == f64::from(u32::try_from(prefix).map_err(|_| ReplayError::IndexOverflow)?) + 1.0 =>
            {
                prefix = prefix.checked_add(1).ok_or(ReplayError::IndexOverflow)?;
                continue;
            }
            Some(0.0) => None,
            Some(1.0) => Some(replacement(&mut input, false)?),
            Some(2.0) => Some(replacement(&mut input, true)?),
            _ => return Err(ReplayError::InvalidMetadata),
        };
        rows.push(ReplayRow {
            seq,
            message,
            replacement,
        });
    }
    Ok((prefix, rows))
}

fn replacement(input: &mut impl Iterator<Item = f64>, exact: bool) -> Result<Replacement, ReplayError> {
    let from = number(input.next())?;
    let to = number(input.next())?;
    let targets = if exact {
        let mut targets = Vec::new();
        while flag(input.next())? {
            targets.push(number(input.next())?);
        }
        Some(targets)
    } else {
        None
    };
    Ok(Replacement { from, to, targets })
}

fn flag(input: Option<f64>) -> Result<bool, ReplayError> {
    match input {
        Some(0.0) => Ok(false),
        Some(1.0) => Ok(true),
        _ => Err(ReplayError::InvalidMetadata),
    }
}

fn number(input: Option<f64>) -> Result<f64, ReplayError> {
    let value = input.ok_or(ReplayError::InvalidMetadata)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ReplayError::InvalidNumber)
    }
}

#[cfg(test)]
mod tests {
    use super::{ReplayError, decode};

    #[test]
    fn validates_capture_discriminants_bounds_and_target_termination() {
        for words in [
            &[1.0, 2.0, 0.0][..],
            &[1.0, 1.0, 3.0, 1.0],
            &[1.0, 1.0, 2.0, 1.0, 1.0, 1.0, 1.0],
        ] {
            assert_eq!(
                decode(0, words.iter().copied()).err(),
                Some(ReplayError::InvalidMetadata)
            );
        }
        assert_eq!(decode(0, [0.0]).err(), Some(ReplayError::InvalidMetadata));
        assert_eq!(decode(0, [f64::NAN, 1.0, 0.0]).err(), Some(ReplayError::InvalidNumber));
        assert_eq!(
            decode(0, [1.0, 1.0, 1.0, 1.0, f64::INFINITY]).err(),
            Some(ReplayError::InvalidNumber)
        );
        assert_eq!(
            decode(0, [1.0, 1.0, 0.0, 7.0, 1.0, 2.0, 1.0, 1.0, 1.0, 1.0, 0.0])
                .map(|(prefix, rows)| prefix + rows.len()),
            Ok(2)
        );
    }
}

#[cfg(test)]
mod prefix {
    use super::project_words;

    #[test]
    fn prefix_slot_cannot_be_removed_again_after_replacement() {
        for len in [1_u32, 2, 255, 256, 257] {
            let n = f64::from(len);
            let mut packet: Vec<_> = (1..=len).flat_map(|seq| [f64::from(seq), 1.0, 0.0]).collect();
            packet.extend([n + 1.0, 1.0, 1.0, 1.0, n]);
            packet.extend([n + 2.0, 1.0, 1.0, 1.0, n]);
            assert_eq!(project_words(0, packet.clone()), Ok(vec![len, len + 1]));
            packet.extend([n + 3.0, 1.0, 1.0, n + 1.0, n + 1.0]);
            let counted = packet.iter().copied().skip(len as usize * 3);
            assert_eq!(project_words(len, counted), Ok(vec![len + 2, len + 1]));
            assert_eq!(project_words(0, packet), Ok(vec![len + 2, len + 1]));
        }
    }
}

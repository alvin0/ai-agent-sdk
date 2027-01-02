use std::fmt;

const PRUNE_MARKER: f64 = 36.0;
const REPLAY_MARKER: f64 = 30.0;
const ARGUMENT_PLACEHOLDER: f64 = 19.0;
const MAX_COUNT: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCompactionWindow;

impl fmt::Display for InvalidCompactionWindow {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("invalid compaction window metadata")
    }
}

impl std::error::Error for InvalidCompactionWindow {}

#[derive(Clone, Copy)]
enum WindowKind {
    Keep,
    Prefix,
    Middle,
    Placeholder,
    EmptyObject,
}

impl WindowKind {
    fn code(&self) -> f64 {
        match self {
            Self::Keep => 0.0,
            Self::Prefix => 1.0,
            Self::Middle => 2.0,
            Self::Placeholder => 3.0,
            Self::EmptyObject => 4.0,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    kind: WindowKind,
    head: f64,
    tail: f64,
    charge: f64,
}

pub(crate) enum Cut {
    Keep,
    Replace(&'static str),
    Slice {
        head: f64,
        suffix: Option<(&'static str, f64)>,
    },
}

impl Window {
    pub(crate) fn cut(self) -> Cut {
        match self.kind {
            WindowKind::Keep => Cut::Keep,
            WindowKind::EmptyObject => Cut::Replace("{}"),
            WindowKind::Placeholder => Cut::Replace(r#"{"_compacted":true}"#),
            WindowKind::Prefix => Cut::Slice {
                head: self.head,
                suffix: None,
            },
            WindowKind::Middle => Cut::Slice {
                head: self.head,
                suffix: Some(("\n…[truncated for compaction]…\n", self.tail)),
            },
        }
    }

    pub(crate) fn debit(self) -> Option<f64> {
        (!matches!(self.kind, WindowKind::EmptyObject)).then_some(self.charge)
    }

    fn single(kind: WindowKind, size: f64, charge: f64) -> Self {
        Self {
            kind,
            head: size,
            tail: 0.0,
            charge,
        }
    }

    fn write(&self, output: &mut Vec<f64>) {
        output.extend([self.kind.code(), self.head, self.tail]);
    }
}

fn text_window(length: f64, allowed: f64, marker: f64) -> Window {
    if length <= allowed {
        return Window::single(WindowKind::Keep, length, length);
    }
    if allowed <= marker {
        return Window::single(WindowKind::Prefix, allowed, allowed);
    }
    let half = (allowed - marker) / 2.0;
    Window {
        kind: WindowKind::Middle,
        head: half.ceil(),
        tail: half.floor(),
        charge: allowed,
    }
}

/// Empty if nothing is pruned. Otherwise returns [before, after] followed by
/// [kind, head, tail] per text block. Windows count Unicode code points.
pub fn plan_compaction_prune(max_chars: f64, lengths: &[u32]) -> Result<Vec<f64>, InvalidCompactionWindow> {
    if !is_count(max_chars) {
        return Err(InvalidCompactionWindow);
    }
    let before: f64 = lengths.iter().copied().map(f64::from).sum();
    if before <= max_chars {
        return Ok(Vec::new());
    }
    let count = u32::try_from(lengths.len()).map_err(|_| InvalidCompactionWindow)?;
    let allowed = (max_chars / f64::from(count)).floor().max(1.0);
    let mut output = vec![before, 0.0];
    let mut after = 0.0;
    for &length in lengths {
        let window = text_window(f64::from(length), allowed, PRUNE_MARKER);
        after += window.charge;
        window.write(&mut output);
    }
    *output.get_mut(1).ok_or(InvalidCompactionWindow)? = after;
    Ok(output)
}

pub(crate) fn normalized(value: f64) -> f64 {
    if value.is_nan() { value } else { value.trunc().max(0.0) }
}

pub(crate) fn replay_window(
    max: f64,
    remaining: f64,
    kind: f64,
    length: f64,
) -> Result<Window, InvalidCompactionWindow> {
    if !is_count(max) || !is_count(remaining) || !is_count(length) {
        return Err(InvalidCompactionWindow);
    }
    let allowed = max.min(remaining);
    match kind {
        0.0 => Ok(text_window(length, allowed, REPLAY_MARKER)),
        1.0 => Ok(argument_window(length, allowed)),
        _ => Err(InvalidCompactionWindow),
    }
}

/// Consumes ordered [kind, length] leaf pairs (0=text, 1=tool arguments).
/// Returns [remaining] followed by [kind, head, tail] per leaf in UTF-16 units.
pub fn plan_compaction_replay(
    max_chars: f64,
    mut remaining: f64,
    leaves: &[f64],
) -> Result<Vec<f64>, InvalidCompactionWindow> {
    let (leaves, remainder) = leaves.as_chunks::<2>();
    if !is_count(max_chars) || !is_count(remaining) || !remainder.is_empty() {
        return Err(InvalidCompactionWindow);
    }
    let mut output = vec![0.0];
    for &[kind, length] in leaves {
        let window = replay_window(max_chars, remaining, kind, length)?;
        remaining -= window.charge;
        window.write(&mut output);
    }
    *output.first_mut().ok_or(InvalidCompactionWindow)? = remaining;
    Ok(output)
}

fn argument_window(length: f64, allowed: f64) -> Window {
    if length <= allowed {
        Window::single(WindowKind::Keep, length, length)
    } else if ARGUMENT_PLACEHOLDER <= allowed {
        Window::single(WindowKind::Placeholder, 0.0, ARGUMENT_PLACEHOLDER)
    } else {
        Window::single(WindowKind::EmptyObject, 0.0, 0.0)
    }
}

pub(crate) fn is_count(value: f64) -> bool {
    (0.0..=MAX_COUNT).contains(&value) && value.fract() == 0.0
}

#[cfg(test)]
mod tests {
    use super::{InvalidCompactionWindow, plan_compaction_prune, plan_compaction_replay};

    #[test]
    fn keeps_small_blocks_and_allocates_odd_windows_in_source_order() {
        assert_eq!(plan_compaction_prune(100.0, &[40, 60]), Ok(Vec::new()));
        assert_eq!(
            plan_compaction_prune(111.0, &[71, 2, 41]),
            Ok(vec![114.0, 76.0, 2.0, 1.0, 0.0, 0.0, 2.0, 0.0, 2.0, 1.0, 0.0])
        );
    }

    #[test]
    fn preserves_the_remaining_replay_budget_after_empty_argument_fallbacks() {
        assert_eq!(
            plan_compaction_replay(40.0, 30.0, &[1.0, 50.0, 1.0, 20.0, 0.0, 50.0]),
            Ok(vec![0.0, 3.0, 0.0, 0.0, 4.0, 0.0, 0.0, 1.0, 11.0, 0.0])
        );
        assert_eq!(plan_compaction_replay(1.0, 1.0, &[0.0]), Err(InvalidCompactionWindow));
    }
}

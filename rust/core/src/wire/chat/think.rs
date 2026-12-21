//! Leading think-tag recognition over JavaScript UTF-16 offsets.

use core::{fmt, ops::Range};

const OPEN: &[u8] = b"<think>";
const CLOSE: &[u8] = b"</think>";

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[repr(u8)]
pub enum ThinkMode {
    Detect = 0,
    Thinking = 1,
    Released = 2,
    AfterThink = 3,
    Text = 4,
}

#[derive(Debug)]
pub struct InvalidThinkMode;

impl fmt::Display for InvalidThinkMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid Chat Completions think mode")
    }
}

impl core::error::Error for InvalidThinkMode {}

impl TryFrom<f64> for ThinkMode {
    type Error = InvalidThinkMode;

    fn try_from(mode: f64) -> Result<Self, Self::Error> {
        match mode {
            0.0 => Ok(Self::Detect),
            1.0 => Ok(Self::Thinking),
            2.0 => Ok(Self::Released),
            3.0 => Ok(Self::AfterThink),
            4.0 => Ok(Self::Text),
            _ => Err(InvalidThinkMode),
        }
    }
}

#[derive(Debug)]
pub struct ThinkPlan {
    pub mode: ThinkMode,
    pub held_start: usize,
    pub reasoning: Range<usize>,
    pub text: Range<usize>,
}

impl ThinkPlan {
    fn empty(mode: ThinkMode, held_start: usize) -> Self {
        Self {
            mode,
            held_start,
            reasoning: 0..0,
            text: 0..0,
        }
    }

    #[must_use]
    pub fn offsets(&self) -> Vec<u32> {
        let positions = [
            self.held_start,
            self.reasoning.start,
            self.reasoning.end,
            self.text.start,
            self.text.end,
        ];
        let offsets = positions.map(u32::try_from);
        match offsets {
            [Ok(held), Ok(reason_start), Ok(reason_end), Ok(text_start), Ok(text_end)] => {
                vec![self.mode as u32, held, reason_start, reason_end, text_start, text_end]
            }
            _ => Vec::new(),
        }
    }
}

/// Scan joined held content and one new chunk. Only source spans cross back
/// to the host so unpaired surrogates remain intact.
#[must_use]
pub fn think_plan(units: &[u16], mode: ThinkMode, flush: bool) -> ThinkPlan {
    if flush {
        let mut plan = ThinkPlan::empty(mode, units.len());
        if !matches!(mode, ThinkMode::Thinking | ThinkMode::Released) && trim_start(units) < units.len() {
            plan.text = 0..units.len();
        }
        return plan;
    }
    match mode {
        ThinkMode::Detect => detect(units),
        ThinkMode::Thinking => thinking(units, trim_start(units), mode),
        ThinkMode::Released => thinking(units, 0, mode),
        ThinkMode::AfterThink => after_think(units, 0),
        ThinkMode::Text => ThinkPlan {
            text: 0..units.len(),
            ..ThinkPlan::empty(mode, units.len())
        },
    }
}

fn detect(units: &[u16]) -> ThinkPlan {
    let start = trim_start(units);
    let remaining = units.get(start..).unwrap_or_default();
    if remaining.get(..OPEN.len()).is_some_and(|head| ascii_eq(head, OPEN)) {
        let after_open = start + OPEN.len();
        let leading = units.get(after_open..).map_or(0, trim_start);
        return thinking(units, after_open + leading, ThinkMode::Thinking);
    }
    if OPEN
        .get(..remaining.len())
        .is_some_and(|head| ascii_eq(remaining, head))
    {
        return ThinkPlan::empty(ThinkMode::Detect, 0);
    }
    ThinkPlan {
        text: 0..units.len(),
        ..ThinkPlan::empty(ThinkMode::Text, units.len())
    }
}

fn thinking(units: &[u16], start: usize, mode: ThinkMode) -> ThinkPlan {
    let content = units.get(start..).unwrap_or_default();
    if let Some(close) = content.windows(CLOSE.len()).position(|part| ascii_eq(part, CLOSE)) {
        let mut plan = after_think(units, start + close + CLOSE.len());
        if content.get(..close).is_some_and(|head| trim_start(head) < head.len()) {
            plan.reasoning = start..start + close;
        }
        return plan;
    }
    let held_start = units.len() - partial_suffix(content);
    let mode = if start < held_start { ThinkMode::Released } else { mode };
    ThinkPlan {
        reasoning: start..held_start,
        ..ThinkPlan::empty(mode, held_start)
    }
}

fn after_think(units: &[u16], mut start: usize) -> ThinkPlan {
    while let Some(rest) = units.get(start..) {
        match rest {
            [0x0d, 0x0a, ..] => start += 2,
            [0x0a, ..] => start += 1,
            _ => break,
        }
    }
    let mode = if start < units.len() {
        ThinkMode::Text
    } else {
        ThinkMode::AfterThink
    };
    ThinkPlan {
        text: start..units.len(),
        ..ThinkPlan::empty(mode, units.len())
    }
}

fn partial_suffix(content: &[u16]) -> usize {
    let max = content.len().min(CLOSE.len() - 1);
    (1..=max)
        .rev()
        .find(|&size| {
            content
                .get(content.len() - size..)
                .zip(CLOSE.get(..size))
                .is_some_and(|(suffix, head)| ascii_eq(suffix, head))
        })
        .unwrap_or(0)
}

fn ascii_eq(units: &[u16], ascii: &[u8]) -> bool {
    units.len() == ascii.len() && units.iter().zip(ascii).all(|(&unit, &byte)| unit == u16::from(byte))
}

fn trim_start(units: &[u16]) -> usize {
    units.iter().take_while(|&&unit| matches!(unit,
        0x09..=0x0d | 0x20 | 0x00a0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )).count()
}

#[cfg(test)]
mod tests {
    use super::{ThinkMode, think_plan};

    #[test]
    fn detects_split_openers_and_drops_only_held_think_prefix_on_flush() {
        let open: Vec<_> = "\u{feff}<thi".encode_utf16().collect();
        assert_eq!(
            think_plan(&open, ThinkMode::Detect, false).offsets(),
            [0, 0, 0, 0, 0, 0]
        );
        assert_eq!(think_plan(&open, ThinkMode::Detect, true).offsets(), [0, 5, 0, 0, 0, 5]);
        assert_eq!(
            think_plan(&open, ThinkMode::Released, true).offsets(),
            [2, 5, 0, 0, 0, 0]
        );
    }

    #[test]
    fn yields_reasoning_and_text_slices_without_normalizing_code_units() {
        let mut units: Vec<_> = "<think>".encode_utf16().collect();
        units.push(0xd800);
        units.extend("</think>\r\n".encode_utf16());
        units.push(0xdc00);
        assert_eq!(
            think_plan(&units, ThinkMode::Detect, false).offsets(),
            [4, 19, 7, 8, 18, 19]
        );
    }
}

#[derive(serde::Serialize)]
pub(super) struct Segment {
    pub kind: SegmentKind,
    pub text: String,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum SegmentKind {
    Reasoning,
    Text,
}

#[derive(serde::Deserialize, serde::Serialize)]
pub(super) struct Splitter {
    mode: ThinkMode,
    held: String,
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            mode: ThinkMode::Detect,
            held: String::new(),
        }
    }
}

impl Splitter {
    pub fn releases_text(&self) -> bool {
        self.mode == ThinkMode::Text
    }

    pub fn read(&mut self, chunk: &str, flush: bool) -> Vec<Segment> {
        if self.releases_text() && !flush {
            return Self::segment(SegmentKind::Text, chunk).into_iter().collect();
        }
        self.held.push_str(chunk);
        let units: Vec<_> = self.held.encode_utf16().collect();
        let plan = think_plan(&units, self.mode, flush);
        let mut segments = Vec::new();
        for (kind, range) in [(SegmentKind::Reasoning, plan.reasoning), (SegmentKind::Text, plan.text)] {
            let text = String::from_utf16_lossy(units.get(range).unwrap_or_default());
            segments.extend(Self::segment(kind, &text));
        }
        self.mode = plan.mode;
        self.held = String::from_utf16_lossy(units.get(plan.held_start..).unwrap_or_default());
        segments
    }

    fn segment(kind: SegmentKind, text: &str) -> Option<Segment> {
        (!text.is_empty()).then(|| Segment {
            kind,
            text: text.into(),
        })
    }
}

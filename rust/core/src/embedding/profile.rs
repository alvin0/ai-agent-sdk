const BACKSLASH: u16 = b'\\' as u16;
const SEPARATOR: u16 = b'|' as u16;
const POST_SEPARATOR: u16 = b':' as u16;
const HAS_POST_REVISION: u16 = 1 << 7;

#[derive(Clone, Copy)]
struct Part<'a> {
    units: &'a [u16],
    escape: bool,
}

impl Part<'_> {
    fn canonical_units(&self) -> impl Iterator<Item = u16> + '_ {
        self.units.iter().flat_map(|&unit| {
            (self.escape && matches!(unit, BACKSLASH | SEPARATOR))
                .then_some(BACKSLASH)
                .into_iter()
                .chain([unit])
        })
    }
}

#[derive(Clone, Copy)]
struct Component<'a> {
    first: Part<'a>,
    post_revision: Option<Part<'a>>,
}

impl Component<'_> {
    fn canonical_units(&self) -> impl Iterator<Item = u16> + '_ {
        self.first.canonical_units().chain(
            self.post_revision
                .iter()
                .flat_map(|revision| [POST_SEPARATOR].into_iter().chain(revision.canonical_units())),
        )
    }
}

fn split_part(words: &[u16]) -> Option<(&[u16], &[u16])> {
    let (&hi, rest) = words.split_first()?;
    let (&lo, rest) = rest.split_first()?;
    let len = (usize::from(hi) << 16) | usize::from(lo);
    rest.split_at_checked(len)
}

fn components(words: &[u16]) -> Option<[Component<'_>; 6]> {
    let (&flags, mut rest) = words.split_first()?;
    if flags > u16::from(u8::MAX) {
        return None;
    }
    let mut next = |index: u16| {
        let (units, remaining) = split_part(rest)?;
        rest = remaining;
        Some(Part {
            units,
            escape: flags & (1 << index) != 0,
        })
    };
    let compat = next(0)?;
    let dimensions = next(1)?;
    let representation = next(2)?;
    let normalization = next(3)?;
    let post = next(4)?;
    let post_revision = next(5)?;
    let revision = next(6)?;
    let mut components = [compat, dimensions, representation, normalization, post, revision].map(|first| Component {
        first,
        post_revision: None,
    });
    if flags & HAS_POST_REVISION != 0 {
        components.get_mut(4)?.post_revision = Some(post_revision);
    } else if !post_revision.units.is_empty() {
        return None;
    }
    rest.is_empty().then_some(components)
}

/// Frames and escapes an embedding space identifier without changing its UTF-16 code units.
pub fn embedding_space_id(words: &[u16]) -> Option<Vec<u16>> {
    let components = components(words)?;
    Some(render(components, words.len()))
}

pub(crate) fn canonical_space(fields: [&str; 6], post_revision: Option<&str>) -> String {
    let fields = fields.map(|s| s.encode_utf16().collect::<Vec<_>>());
    let revision = post_revision.map(|s| s.encode_utf16().collect::<Vec<_>>());
    let mut components = fields.each_ref().map(|units| Component {
        first: Part { units, escape: true },
        post_revision: None,
    });
    if let Some(post) = components.get_mut(4) {
        post.post_revision = revision.as_deref().map(|units| Part { units, escape: true });
    }
    String::from_utf16_lossy(&render(components, 64))
}

fn render(components: [Component<'_>; 6], capacity: usize) -> Vec<u16> {
    let mut result = Vec::with_capacity(capacity);
    result.extend("emb:1".encode_utf16());
    for component in components {
        result.push(SEPARATOR);
        result.extend(component.canonical_units());
    }
    result
}

/// Compare component values separately, even for unusual host representations of dimensions.
pub fn embedding_spaces_equal(left: &[u16], right: &[u16]) -> Option<bool> {
    let left = components(left)?;
    let right = components(right)?;
    Some(
        left.iter()
            .zip(right.iter())
            .all(|(a, b)| a.canonical_units().eq(b.canonical_units())),
    )
}

#[cfg(test)]
mod tests {
    use super::{embedding_space_id, embedding_spaces_equal};

    fn packet(flags: u16, parts: [&str; 7]) -> Vec<u16> {
        let mut words = vec![flags];
        for part in parts {
            words.extend([0, u16::try_from(part.len()).unwrap_or_default()]);
            words.extend(part.encode_utf16());
        }
        words
    }

    #[test]
    fn frames_space_and_distinguishes_escape_boundaries() {
        let flags = 0b0101_1101;
        let normal = packet(flags, ["a|b", "12", "dense-float32", "unknown", "none", "", "r\\1"]);
        let other = packet(flags, ["a\\|b", "12", "dense-float32", "unknown", "none", "", "r\\1"]);
        let expected = r"emb:1|a\|b|12|dense-float32|unknown|none|r\\1";
        assert_eq!(embedding_space_id(&normal), Some(expected.encode_utf16().collect()));
        assert_eq!(embedding_spaces_equal(&normal, &normal), Some(true));
        assert_eq!(embedding_spaces_equal(&normal, &other), Some(false));
        assert_eq!(embedding_space_id(&[0, 0, 1]), None);
    }

    #[test]
    fn compares_the_rendered_post_processing_component() {
        let flags = 0b1111_1101;
        let left = packet(flags, ["id", "0", "rep", "none", "a:b", "c", "1"]);
        let right = packet(flags, ["id", "0", "rep", "none", "a", "b:c", "1"]);
        assert_eq!(embedding_spaces_equal(&left, &right), Some(true));
    }
}

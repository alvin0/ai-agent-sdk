//! Synchronous Get subset of the shared host register protocol. A probe
//! captures one thrown read and continues; ordinary reads throw immediately.
use super::{Js, JsResult};

pub(super) enum Fact {
    Undefined,
    Null,
    Boolean,
    Number(f64),
    Thrown,
    Register,
}

pub(super) struct Row<const N: usize> {
    pub facts: [Fact; N],
}

pub(super) fn read<J: Js, const N: usize>(
    js: J,
    batch: &J::Value,
    source: &J::Value,
    (keys, probes): ([&'static str; N], bool),
) -> JsResult<J, Row<N>> {
    const {
        assert!(N > 0);
    }
    let method = if probes { "probes" } else { "fields" };
    let reply = js.call_static(batch, method, &[source.clone(), js.string(&keys.join(" "))])?;
    let bytes = js.copy_effect_bytes(&js.get_object_static(&reply, "facts")?)?;
    if bytes.len() != 9 * N {
        return Err(js.error("TypeError", "Invalid host register reply"));
    }
    let (numbers, tags) = bytes.split_at(N * 8);
    let mut facts = std::array::from_fn(|_| Fact::Undefined);
    for ((fact, tag), number) in facts.iter_mut().zip(tags).zip(numbers.as_chunks::<8>().0) {
        *fact = match tag {
            0 => Fact::Undefined,
            1 => Fact::Null,
            2 | 3 => Fact::Boolean,
            5 => Fact::Number(f64::from_ne_bytes(*number)),
            7 => Fact::Thrown,
            _ => Fact::Register,
        };
    }
    Ok(Row { facts })
}

//! Synchronous Get subset of the shared host register protocol. A probe
//! captures one thrown read and continues; ordinary reads throw immediately.
use super::{Js, JsResult};

pub(super) enum Fact {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    Thrown,
    Register,
}

pub(super) struct Row<V, const N: usize> {
    pub facts: [Fact; N],
    reply: V,
}

impl<V, const N: usize> Row<V, N> {
    pub fn values<J: Js<Value = V>>(self, js: J) -> JsResult<J, Vec<V>> {
        let mut registers = None;
        self.facts
            .into_iter()
            .enumerate()
            .map(|(i, fact)| {
                Ok(match fact {
                    Fact::Undefined => js.undefined(),
                    Fact::Null => js.null(),
                    Fact::Boolean(v) => js.boolean(v),
                    Fact::Number(v) => js.number(v),
                    Fact::Thrown => {
                        let values = js.get_object_static(&self.reply, "registers")?;
                        return Err(js.throw(js.get(&values, &i.to_string())?));
                    }
                    Fact::Register => {
                        let values = match registers.as_ref() {
                            Some(value) => value,
                            None => registers.insert(js.get_object_static(&self.reply, "registers")?),
                        };
                        js.get(values, &i.to_string())?
                    }
                })
            })
            .collect()
    }
}

pub(super) fn read<J: Js, const N: usize>(
    js: J,
    batch: &J::Value,
    source: &J::Value,
    (keys, probes): ([&'static str; N], bool),
) -> JsResult<J, Row<J::Value, N>> {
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
            2 | 3 => Fact::Boolean(*tag == 3),
            5 => Fact::Number(f64::from_ne_bytes(*number)),
            7 => Fact::Thrown,
            _ => Fact::Register,
        };
    }
    Ok(Row { facts, reply })
}

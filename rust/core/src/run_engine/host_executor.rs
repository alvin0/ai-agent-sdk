//! A domain supplies the typed effect and receipt of one observable host interaction.
//! Bindings use WireAction at the carrier boundary and retain live references locally.
pub enum HostAction<E, O, X> {
    Effect(E),
    Finish(O),
    Throw(X),
}

pub trait HostOperation {
    type Effect;
    type Receipt;
    type Output;
    type Error;

    fn resume(&mut self, receipt: Self::Receipt) -> HostAction<Self::Effect, Self::Output, Self::Error>;
}

/// The only action encoder. K is a capability key, A is a tuple of ordered
/// arguments (use an empty array for zero arguments), V is terminal data.
/// Serialize directly in the existing ticket to preserve borrowed RawValue.
#[derive(serde::Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum WireAction<K, A, V = ()> {
    CallUser {
        key: K,
        args: A,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        watch: bool,
    },
    Fetch {
        key: K,
        args: A,
    },
    Emit {
        key: K,
        args: A,
    },
    Build {
        key: K,
        args: A,
    },
    Await {
        key: K,
    },
    Finish {
        value: V,
    },
    Throw {
        key: K,
    },
}

impl<K, A> WireAction<K, A> {
    pub fn call(key: K, args: A) -> Self {
        Self::CallUser {
            key,
            args,
            watch: false,
        }
    }
}

/// A heterogeneous owner may instead deserialize an adjacently tagged enum
/// with tag "key" and content "value". Ticket validation stays with the owner.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireReply<K, V> {
    pub key: K,
    pub value: V,
}

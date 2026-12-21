//! Stable cache-key format and cache admission.

use sha2::{Digest, Sha256};

use super::text_packet;

pub fn cache_key(packet: &[u16]) -> Option<String> {
    key_fields(text_packet::fields(packet).map(|field| field.map(String::from_utf16_lossy)))
}

pub(crate) fn key_fields(mut fields: impl Iterator<Item = Option<String>>) -> Option<String> {
    let scope = fields.next()??;
    let identity = fields.next()??;
    let model_revision = fields.next()??;
    let revision = fields.next()??;
    let purpose = fields.next()??;
    let recipe = fields.next()??;
    let dimensions = fields.next()??;
    let post_kind = fields.next()??;
    let post_revision = fields.next()??;
    let content_digest = hash_content(fields)?;
    let mut outer = Sha256::new();
    let model = format!("{identity}#{model_revision}#{revision}");
    let recipe = format!("{purpose}#{recipe}");
    let shape = if post_kind.is_empty() {
        format!("{dimensions}#none")
    } else {
        format!("{dimensions}#{post_kind}:{post_revision}")
    };
    for (index, component) in ["embcache:1", &scope, &model, &recipe, &shape, &content_digest]
        .into_iter()
        .enumerate()
    {
        if index != 0 {
            outer.update(b"|");
        }
        hash_escaped(&mut outer, component);
    }
    Some(format!("{:x}", outer.finalize()))
}

fn hash_content(mut fields: impl Iterator<Item = Option<String>>) -> Option<String> {
    let mut hash = Sha256::new();
    let mut first = true;
    while let Some(kind) = fields.next() {
        if !first {
            hash.update(b"|");
        }
        first = false;
        hash.update(kind?);
        hash.update(b":");
        hash_escaped(&mut hash, &fields.next()??);
    }
    Some(format!("{:x}", hash.finalize()))
}

fn hash_escaped(hash: &mut Sha256, value: &str) {
    let mut tail = value.as_bytes();
    while let Some(position) = tail.iter().position(|byte| matches!(byte, b'|' | b'\\')) {
        let Some((prefix, remaining)) = tail.split_at_checked(position) else {
            break;
        };
        hash.update(prefix);
        hash.update(b"\\");
        let Some((escaped, rest)) = remaining.split_first_chunk::<1>() else {
            break;
        };
        hash.update(escaped);
        tail = rest;
    }
    hash.update(tail);
}

pub fn cache_extent(length: f64, dimensions: Option<f64>) -> bool {
    length > 0.0 && dimensions.is_none_or(|width| width <= 0.0 || width.is_nan() || length == width)
}

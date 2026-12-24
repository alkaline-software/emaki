//! Small accessors over `serde_json::Value` so the builder reads like the
//! transcript it parses instead of like a chain of `and_then`s.

use std::borrow::Cow;

use serde_json::{Map, Value};

/// The value under `key`. Looked for one by one in what is no longer than
/// a transcript's row: hashing the key took longer, and a session is a
/// few million of these at every build.
pub fn field<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let map = v.as_object()?;
    if map.len() > 32 {
        return map.get(key);
    }
    map.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    field(v, key).and_then(Value::as_str).unwrap_or("")
}

pub fn bool_of(v: &Value, key: &str) -> bool {
    field(v, key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn u64_of(v: &Value, key: &str) -> u64 {
    field(v, key)
        .and_then(|x| x.as_u64().or_else(|| x.as_f64().map(|f| f.max(0.0) as u64)))
        .unwrap_or(0)
}

pub fn obj_of<'a>(v: &'a Value, key: &str) -> Option<&'a Map<String, Value>> {
    field(v, key).and_then(Value::as_object)
}

pub fn arr_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    field(v, key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// The row's message content, as a list of blocks. A string content becomes
/// one text block so callers never branch on the shape.
pub fn blocks(row: &Value) -> Cow<'_, [Value]> {
    match field(row, "message").and_then(|m| field(m, "content")) {
        Some(Value::String(s)) => vec![serde_json::json!({"type": "text", "text": s})].into(),
        Some(Value::Array(a)) => a.as_slice().into(),
        _ => Cow::Borrowed(&[]),
    }
}

pub fn block_type(b: &Value) -> &str {
    str_of(b, "type")
}

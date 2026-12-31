//! Pure response normalization for QQ Music payloads.
//!
//! External JSON is converted into validated domain models here. This module
//! performs no network or UI work; callers continue to import the same items
//! from `crate::qqmusic::parsing`.

use serde_json::Value;

mod collection;
mod lyrics;
mod track;

pub(super) use collection::{
    normalize_album_detail, normalize_singer_detail, normalize_track_page,
};
pub(super) use lyrics::decode_possible_base64;
pub(super) use track::{normalize_playlist_track, normalize_track};

pub(super) fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(found) = value.get(*key) {
            let text = value_to_string(found);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

pub(super) fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        _ => String::new(),
    }
}

pub(super) fn value_to_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse::<u64>().ok(),
        _ => None,
    }
}

pub(super) fn value_to_u32(value: &Value) -> Option<u32> {
    value_to_u64(value).and_then(|value| u32::try_from(value).ok())
}

pub(super) fn value_to_usize(value: &Value) -> Option<usize> {
    value_to_u64(value).and_then(|value| usize::try_from(value).ok())
}

fn strip_html(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut inside_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => output.push(ch),
            _ => {}
        }
    }
    output
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

pub(super) fn find_object_with_keys<'a>(value: &'a Value, required: &[&str]) -> Option<&'a Value> {
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(value);
    while let Some(current) = queue.pop_front() {
        if let Some(object) = current.as_object() {
            if required.iter().all(|key| object.contains_key(*key)) {
                return Some(current);
            }
            for child in object.values() {
                if child.is_object() || child.is_array() {
                    queue.push_back(child);
                }
            }
        } else if let Some(array) = current.as_array() {
            for child in array {
                if child.is_object() || child.is_array() {
                    queue.push_back(child);
                }
            }
        }
    }
    None
}

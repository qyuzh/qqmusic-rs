use base64::Engine as _;

pub(in crate::qqmusic) fn decode_possible_base64(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('[') || trimmed.contains('\n') {
        return value.to_string();
    }
    match base64::engine::general_purpose::STANDARD.decode(trimmed) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| value.to_string()),
        Err(_) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_lyrics_but_keeps_plain_lrc() {
        assert_eq!(decode_possible_base64("5pm05aSp"), "晴天");
        assert_eq!(decode_possible_base64("[00:00.00]test"), "[00:00.00]test");
    }
}

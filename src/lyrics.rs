use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub timestamp_ms: u64,
    pub text: String,
    pub translation: Option<String>,
}

pub fn parse_lrc(lrc: &str, translation: &str) -> Vec<LyricLine> {
    let timed = parse_timed_lines(lrc, 0);
    let translation_offset = scan_offset(lrc).unwrap_or(0);
    let translations = parse_timed_lines(translation, translation_offset)
        .into_iter()
        .collect::<HashMap<_, _>>();

    let mut lines = timed
        .into_iter()
        .map(|(timestamp_ms, text)| (timestamp_ms, text.trim().to_string()))
        .filter(|(_, text)| !text.is_empty())
        .map(|(timestamp_ms, text)| LyricLine {
            timestamp_ms,
            translation: translations.get(&timestamp_ms).cloned(),
            text,
        })
        .collect::<Vec<_>>();
    lines.sort_by_key(|line| line.timestamp_ms);
    deduplicate(lines)
}

pub fn active_line_index(lines: &[LyricLine], position_ms: u64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let index = lines.partition_point(|line| line.timestamp_ms <= position_ms);
    index.checked_sub(1)
}

fn parse_timed_lines(input: &str, initial_offset_ms: i64) -> Vec<(u64, String)> {
    let mut offset_ms = initial_offset_ms;
    let mut lines = Vec::new();
    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(offset) = parse_offset(line) {
            offset_ms = offset;
            continue;
        }
        let timestamps = timestamp_regex()
            .captures_iter(line)
            .filter_map(|captures| {
                let minutes = captures.get(1)?.as_str().parse::<u64>().ok()?;
                let seconds = captures.get(2)?.as_str().parse::<u64>().ok()?;
                let fraction = captures
                    .get(3)
                    .map(|value| value.as_str())
                    .map(parse_fraction_ms)
                    .unwrap_or(0);
                Some(minutes.saturating_mul(60_000) + seconds.saturating_mul(1000) + fraction)
            })
            .collect::<Vec<_>>();
        if timestamps.is_empty() {
            continue;
        }
        let text = strip_timestamps(line).trim().to_string();
        for timestamp in timestamps {
            let adjusted = (timestamp as i64 + offset_ms).max(0) as u64;
            lines.push((adjusted, text.clone()));
        }
    }
    lines.sort_by_key(|(timestamp, _)| *timestamp);
    lines
}

fn deduplicate(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    let mut output: Vec<LyricLine> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some(previous) = output.last_mut()
            && previous.timestamp_ms == line.timestamp_ms
        {
            if !line.text.is_empty() {
                previous.text = line.text;
            }
            if previous.translation.is_none() {
                previous.translation = line.translation;
            }
            continue;
        }
        output.push(line);
    }
    output
}

fn parse_fraction_ms(value: &str) -> u64 {
    match value.len() {
        1 => value.parse::<u64>().unwrap_or(0).saturating_mul(100),
        2 => value.parse::<u64>().unwrap_or(0).saturating_mul(10),
        _ => value.parse::<u64>().unwrap_or(0),
    }
}

fn parse_offset(line: &str) -> Option<i64> {
    let inner = line.strip_prefix("[offset:")?.strip_suffix(']')?;
    inner.trim().parse::<i64>().ok()
}

fn scan_offset(input: &str) -> Option<i64> {
    input.lines().find_map(|line| parse_offset(line.trim()))
}

fn strip_timestamps(line: &str) -> String {
    timestamp_regex().replace_all(line, "").into_owned()
}

fn timestamp_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").expect("valid LRC timestamp regex")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_timestamps_and_translation() {
        let lrc = "[ti:test]\n[offset:10]\n[00:01.50][00:03.00]Hello\n[00:05.25]World\n";
        let trans = "[00:01.50]你好\n[00:05.25]世界\n";
        let lines = parse_lrc(lrc, trans);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].timestamp_ms, 1510);
        assert_eq!(lines[0].text, "Hello");
        assert_eq!(lines[0].translation.as_deref(), Some("你好"));
        assert_eq!(lines[1].timestamp_ms, 3010);
        assert_eq!(lines[2].translation.as_deref(), Some("世界"));
    }

    #[test]
    fn finds_active_line() {
        let lines = vec![
            LyricLine {
                timestamp_ms: 1000,
                text: "a".into(),
                translation: None,
            },
            LyricLine {
                timestamp_ms: 3000,
                text: "b".into(),
                translation: None,
            },
        ];
        assert_eq!(active_line_index(&lines, 500), None);
        assert_eq!(active_line_index(&lines, 2500), Some(0));
        assert_eq!(active_line_index(&lines, 5000), Some(1));
    }
}

use super::*;

pub(super) fn snapshot_from_parts(
    mut entries: Vec<AudioCacheEntry>,
    limit_bytes: Option<u64>,
) -> AudioCacheSnapshot {
    entries.sort_by(|left, right| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right.last_accessed_secs.cmp(&left.last_accessed_secs))
            .then_with(|| left.track.title.cmp(&right.track.title))
            .then_with(|| left.track.mid.cmp(&right.track.mid))
            .then_with(|| quality_rank(right.quality).cmp(&quality_rank(left.quality)))
    });
    let total_bytes = entries.iter().map(|entry| entry.size_bytes).sum();
    AudioCacheSnapshot {
        entries,
        total_bytes,
        limit_bytes,
    }
}

pub(super) fn enforce_limit(index: &mut CacheIndex) -> Vec<AudioCacheEntry> {
    let Some(limit) = index.limit_bytes else {
        return Vec::new();
    };
    let mut total = index
        .entries
        .iter()
        .map(|entry| entry.size_bytes)
        .sum::<u64>();
    if total <= limit {
        return Vec::new();
    }
    let mut candidates = index
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.pinned)
        .map(|(position, entry)| (position, entry.last_accessed_secs))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|(_, last_accessed)| *last_accessed);

    let mut remove = HashSet::new();
    for (position, _) in candidates {
        if total <= limit {
            break;
        }
        total = total.saturating_sub(index.entries[position].size_bytes);
        remove.insert(position);
    }

    let mut kept = Vec::with_capacity(index.entries.len().saturating_sub(remove.len()));
    let mut evicted = Vec::with_capacity(remove.len());
    for (position, entry) in std::mem::take(&mut index.entries).into_iter().enumerate() {
        if remove.contains(&position) {
            evicted.push(entry);
        } else {
            kept.push(entry);
        }
    }
    index.entries = kept;
    evicted
}

pub(super) fn parse_cache_filename(file_name: &str) -> Option<(String, Quality)> {
    let path = Path::new(file_name);
    let extension = path.extension()?.to_str()?;
    let stem = path.file_stem()?.to_str()?;
    let (mid, quality_key) = stem.rsplit_once('-')?;
    if validate_track_mid(mid).is_err() {
        return None;
    }
    let quality = match quality_key {
        "standard" => Quality::Standard,
        "high" => Quality::High,
        "lossless" => Quality::Lossless,
        "preview" => Quality::Preview,
        _ => return None,
    };
    (quality.extension() == extension).then_some((mid.to_string(), quality))
}

pub(super) fn validate_track_mid(track_mid: &str) -> Result<(), AudioCacheError> {
    if track_mid.is_empty() || track_mid.chars().any(|ch| !ch.is_ascii_alphanumeric()) {
        Err(AudioCacheError::InvalidTrackMid)
    } else {
        Ok(())
    }
}

pub(super) fn cache_key(track_mid: &str, quality: Quality) -> String {
    format!("{track_mid}-{}", quality.cache_key())
}

pub(super) fn audio_file_name(track_mid: &str, quality: Quality) -> String {
    format!(
        "{track_mid}-{}.{}",
        quality.cache_key(),
        quality.extension()
    )
}

pub(super) fn quality_rank(quality: Quality) -> u8 {
    match quality {
        Quality::Lossless => 4,
        Quality::High => 3,
        Quality::Standard => 2,
        Quality::Preview => 1,
    }
}

pub(super) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// The regular English -s forms the keyboard can recognize from a known
/// stem. The word-list builder can omit these same forms from exact lookup.
pub fn regular_stem(lower: &str) -> Option<&str> {
    if lower.len() < 5 || !lower.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let stem = lower.strip_suffix('s')?;
    if stem.ends_with(['s', 'x', 'z']) || stem.ends_with("ch") || stem.ends_with("sh") {
        return None;
    }
    if let Some(base) = stem.strip_suffix('y')
        && !base.ends_with(['a', 'e', 'i', 'o', 'u'])
    {
        return None;
    }
    Some(stem)
}

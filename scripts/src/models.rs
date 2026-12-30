//! Fetch complete English-to-target Mozilla model sets for desktop releases.
use crate::{download, hash};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

const INDEX: &str = "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-models-v2/records";
const CDN: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";
const LANGS: &[&str] = &["fr", "de", "es", "zh-Hans", "ja", "ko", "ar", "vi"];

struct Set<'a> {
    architecture: &'a str,
    version: &'a str,
    filter: &'a str,
    files: BTreeMap<&'a str, &'a Value>,
}

fn version(text: &str) -> Vec<i64> {
    text.split(['a', '.'])
        .map(|n| n.parse::<u32>().unwrap_or(0) as i64)
        .collect()
}

fn select<'a>(records: &'a [Value], lang: &str) -> Result<Option<Set<'a>>> {
    // Keep index order for ties. Android and desktop may have identical
    // version numbers but differing filters, and vocabularies cannot be mixed.
    let mut sets: Vec<Set> = Vec::new();
    for r in records {
        if r["sourceLanguage"] != "en" || r["targetLanguage"] != lang {
            continue;
        }
        let v = r["version"].as_str().unwrap_or("");
        if version(v).first() != Some(&3) {
            continue;
        }
        let arch = r["architecture"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("base");
        let filter = r["filter_expression"].as_str().unwrap_or("");
        let i = sets
            .iter()
            .position(|s| (s.architecture, s.version, s.filter) == (arch, v, filter))
            .unwrap_or_else(|| {
                sets.push(Set {
                    architecture: arch,
                    version: v,
                    filter,
                    files: BTreeMap::new(),
                });
                sets.len() - 1
            });
        sets[i]
            .files
            .insert(r["fileType"].as_str().context("missing file type")?, r);
    }
    Ok(sets
        .into_iter()
        .filter(|s| {
            let has = |k: &str| s.files.contains_key(k);
            has("model") && (has("vocab") || has("srcvocab") && has("trgvocab"))
        })
        .min_by_key(|s| {
            let rank = ["base-memory", "base", "tiny"]
                .iter()
                .position(|&a| a == s.architecture)
                .unwrap_or(9);
            (
                rank,
                version(s.version)
                    .into_iter()
                    .map(|n| -n)
                    .collect::<Vec<_>>(),
            )
        }))
}

fn fetch(record: &Value) -> Result<Vec<u8>> {
    let attachment = &record["attachment"];
    let location = attachment["location"]
        .as_str()
        .context("missing attachment")?;
    let mut data = download(&format!("{CDN}{location}"))?;
    if let Some(sha) = attachment["hash"].as_str() {
        ensure!(hash(&data) == sha, "attachment hash mismatch");
    }
    if data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        data = zstd::decode_all(&data[..])?;
    }
    if let Some(sha) = record["decompressedHash"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        ensure!(hash(&data) == sha, "decompressed hash mismatch");
    }
    Ok(data)
}

pub fn models(out: &Path, languages: &[&str]) -> Result<()> {
    let langs = if languages.is_empty() {
        LANGS
    } else {
        languages
    };
    ensure!(
        langs
            .iter()
            .all(|lang| !lang.is_empty()
                && lang.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')),
        "invalid language code"
    );
    let index: Value = serde_json::from_slice(&download(INDEX)?)?;
    let records = index["data"].as_array().context("missing records")?;
    fs::create_dir_all(out)?;
    for &lang in langs {
        let Some(set) = select(records, lang)? else {
            println!("{lang}: no complete model set");
            continue;
        };
        let mut files = vec![];
        for (suffix, key) in [
            ("model.bin", "model"),
            ("src.spm", "srcvocab"),
            ("trg.spm", "trgvocab"),
        ] {
            let row = set
                .files
                .get(key)
                .or_else(|| set.files.get("vocab"))
                .context("incomplete model set")?;
            let data = fetch(row).with_context(|| format!("{lang} {suffix}"))?;
            files.push((out.join(format!("en-{lang}.{suffix}")), data));
        }
        // Finish verifying all three files before replacing any of them.
        for (path, data) in files {
            fs::write(path, data)?;
        }
        let platform = if set.filter.is_empty() {
            "desktop"
        } else {
            set.filter
        };
        println!("{lang}: {} {} {platform}", set.architecture, set.version);
    }
    let mut sums = BTreeMap::new();
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|s| s.starts_with("en-")) else {
            continue;
        };
        sums.insert(name.to_owned(), hash(&fs::read(entry.path())?));
    }
    let manifest: String = sums
        .into_iter()
        .map(|(name, sha)| format!("{sha}  {name}\n"))
        .collect();
    fs::write(out.join("SHA256SUMS"), manifest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_sets_only_and_never_mix_platforms() {
        let record = |file, arch, ver, filter| {
            serde_json::json!({
                "sourceLanguage":"en","targetLanguage":"ko","fileType":file,
                "architecture":arch, "version":ver,"filter_expression":filter
            })
        };
        let mut rows = vec![
            record("model", "base-memory", "3.1", ""),
            record("vocab", "base-memory", "3.1", "android"),
            record("model", "base", "3.2", ""),
            record("vocab", "base", "3.2", ""),
            record("model", "base-memory", "4.0", ""),
            record("vocab", "base-memory", "4.0", ""),
        ];
        assert_eq!(select(&rows, "ko").unwrap().unwrap().architecture, "base");
        rows.push(record("srcvocab", "base-memory", "3.1", ""));
        rows.push(record("trgvocab", "base-memory", "3.1", ""));
        assert_eq!(select(&rows, "ko").unwrap().unwrap().version, "3.1");
        assert!(select(&rows, "ja").unwrap().is_none());
    }
}

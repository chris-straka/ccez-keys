//! Generate the Android offline reading pages. See CREDITS.md for licences.
use crate::{download, hash};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::new(), Compression::best());
    out.write_all(bytes)?;
    Ok(out.finish()?)
}

fn furigana_index(input: impl BufRead) -> Result<(Vec<u8>, usize)> {
    // The initial character's low byte selects one of 256 sorted gzip pages.
    let mut pages = vec![Vec::new(); 256];
    let mut count = 0;
    for line in input.lines() {
        let line = line?;
        let mut fields = line.split('\t');
        let word = fields.next().unwrap();
        let reading = fields.next().context("missing reading")?;
        let parts: Vec<_> = fields.collect();
        // Ignore single kanji glosses.
        if parts.is_empty() {
            continue;
        }
        let (pairs, rest) = parts.as_chunks::<2>();
        ensure!(
            rest.is_empty()
                && pairs.iter().map(|p| p[0]).collect::<String>() == word
                && pairs
                    .iter()
                    .map(|p| if p[1].is_empty() { p[0] } else { p[1] })
                    .collect::<String>()
                    == reading,
            "misaligned furigana for {word}"
        );
        let page = word.chars().next().context("empty word")? as usize % 256;
        pages[page].push(format!("{line}\n"));
        count += 1;
    }
    ensure!(count > 0, "no furigana in input");
    // Absolute big-endian offsets include the end of the last page.
    let mut out = vec![0; 257 * 4];
    for (index, mut page) in pages.into_iter().enumerate() {
        page.sort_unstable();
        let offset = u32::try_from(out.len())?;
        out[index * 4..][..4].copy_from_slice(&offset.to_be_bytes());
        out.extend(gzip(page.concat().as_bytes())?);
    }
    let end = u32::try_from(out.len())?;
    out[256 * 4..257 * 4].copy_from_slice(&end.to_be_bytes());
    Ok((out, count))
}

pub fn furigana(input: &str, output: &Path) -> Result<()> {
    let (data, count) = furigana_index(BufReader::new(MultiGzDecoder::new(File::open(input)?)))?;
    fs::write(output, data)?;
    println!("{count} readings");
    Ok(())
}

fn source(cache: &Path, url: &str, sha: &str) -> Result<File> {
    let path = cache.join(url.rsplit('/').next().unwrap());
    if !path.exists() {
        let data = download(url)?;
        ensure!(hash(&data) == sha, "hash mismatch for {url}");
        fs::write(&path, &data)?;
    } else {
        ensure!(
            hash(&fs::read(&path)?) == sha,
            "hash mismatch for {}",
            path.display()
        );
    }
    Ok(File::open(path)?)
}

#[derive(Deserialize)]
struct Hanzi {
    character: char,
    decomposition: String,
    pinyin: Vec<String>,
    #[serde(default)]
    definition: String,
    radical: String,
    matches: Option<Vec<serde::de::IgnoredAny>>,
    #[serde(default)]
    etymology: Etymology,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Etymology {
    semantic: String,
    phonetic: String,
}

#[derive(Deserialize)]
struct Graphics {
    character: char,
    medians: Vec<Vec<[f64; 2]>>,
}

// Order after the character: Mandarin, gloss, radical, strokes, components,
// semantic component and phonetic component.
type Fields = [String; 7];

fn fields(h: Hanzi) -> Fields {
    let mut parts: String = h
        .decomposition
        .chars()
        .filter(|c| !matches!(c, '\u{2ff0}'..='\u{2fff}'))
        .collect();
    if parts.contains(['？', h.character]) {
        parts.clear();
    }
    let count = h.matches.map_or(0, |a| a.len());
    [
        h.pinyin.into_iter().next().unwrap_or_default(),
        h.definition,
        h.radical,
        if count == 0 {
            String::new()
        } else {
            count.to_string()
        },
        parts,
        h.etymology.semantic,
        h.etymology.phonetic,
    ]
}

fn supplement(entries: &mut BTreeMap<char, Fields>, input: impl Read) -> Result<()> {
    for line in BufReader::new(input).lines() {
        let line = line?;
        let Some(data) = line.strip_prefix("U+") else {
            continue;
        };
        let mut parts = data.splitn(3, '\t');
        let code = u32::from_str_radix(parts.next().unwrap(), 16)?;
        if !(0x3400..=0x9fff).contains(&code) {
            continue;
        }
        let index = match parts.next() {
            Some("kMandarin") => 0,
            Some("kDefinition") => 1,
            Some("kTotalStrokes") => 3,
            _ => continue,
        };
        let value = parts.next().context("missing Unihan field")?;
        let row = entries.entry(char::from_u32(code).unwrap()).or_default();
        if row[index].is_empty() {
            row[index] = if index == 1 {
                value
            } else {
                value
                    .split_whitespace()
                    .next()
                    .context("empty Unihan field")?
            }
            .into();
        }
    }
    Ok(())
}

fn pages<T: AsRef<[String]>>(
    out: &Path,
    name: &str,
    notice: &str,
    rows: BTreeMap<char, T>,
) -> Result<()> {
    let count = rows.len();
    let mut pages = BTreeMap::new();
    for (c, fields) in rows {
        let page = pages
            .entry(c as u32 >> 12)
            .or_insert_with(|| format!("# {notice}\n"));
        page.push(c);
        for field in fields.as_ref() {
            let value = field.trim();
            ensure!(
                !value.contains(['\r', '\n', '\t']),
                "invalid TSV field for {c}"
            );
            page.push('\t');
            page.push_str(value);
        }
        page.push('\n');
    }
    for (number, page) in pages {
        fs::write(
            out.join(format!("{name}{number}.bin")),
            gzip(page.as_bytes())?,
        )?;
    }
    println!("{name} {count}");
    Ok(())
}

pub fn inspect(cache: &Path, out: &Path) -> Result<()> {
    fs::create_dir_all(cache)?;
    fs::create_dir_all(out)?;
    const HANZI: &str = "https://raw.githubusercontent.com/skishore/makemeahanzi/bddc96d41bef78427ed0e034e9f7e31d71fd1b92/";
    let dictionary = source(
        cache,
        &format!("{HANZI}dictionary.txt"),
        "744bb05d5b0742e9ee35c37791f94d56a173349b3367569e7ca11e510364d203",
    )?;
    let unihan = source(
        cache,
        "https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip",
        "f7a48b2b545acfaa77b2d607ae28747404ce02baefee16396c5d2d7a8ef34b5e",
    )?;
    let graphics = source(
        cache,
        &format!("{HANZI}graphics.txt"),
        "a28c478b5178e98f67f510b2d52fde08a69dc664654ef43498253b9b764d46ee",
    )?;
    let mut entries = BTreeMap::new();
    for line in BufReader::new(dictionary).lines() {
        let h: Hanzi = serde_json::from_str(&line?)?;
        entries.insert(h.character, fields(h));
    }
    let mut zip = zip::ZipArchive::new(unihan)?;
    for file in ["Unihan_Readings.txt", "Unihan_IRGSources.txt"] {
        supplement(&mut entries, zip.by_name(file)?)?;
    }
    pages(
        out,
        "han",
        "Unihan and Make Me a Hanzi dictionary, selected and reformatted for Keys, 2026-12-16. See NOTICE.txt.",
        entries,
    )?;
    let mut paths = BTreeMap::new();
    for line in BufReader::new(graphics).lines() {
        let g: Graphics = serde_json::from_str(&line?)?;
        // Baseline is 900 units below the top of a 1024-unit square.
        let strokes: Vec<_> = g
            .medians
            .iter()
            .map(|stroke| {
                stroke
                    .iter()
                    .map(|[x, y]| format!("{x},{}", 900.0 - y))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        paths.insert(g.character, strokes);
    }
    pages(
        out,
        "strokes",
        "Make Me a Hanzi stroke medians only, y-axis flipped for Keys, 2026-12-16. See ARPHICPL.TXT.",
        paths,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn furigana_page_offsets_include_empty_pages_and_last_end() {
        let row = "日本語\tにほんご\t日\tに\t本\tほん\t語\tご\n";
        let (bytes, count) = furigana_index(format!("日\tday\n{row}").as_bytes()).unwrap();
        let offsets: Vec<_> = bytes[..1028]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| u32::from_be_bytes(*v) as usize)
            .collect();
        assert_eq!(count, 1);
        assert_eq!(offsets[0], 1028);
        assert_eq!(offsets[256], bytes.len());
        for (i, pair) in offsets.windows(2).enumerate() {
            let mut text = String::new();
            MultiGzDecoder::new(&bytes[pair[0]..pair[1]])
                .read_to_string(&mut text)
                .unwrap();
            assert_eq!(text, if i == ('日' as usize) % 256 { row } else { "" });
        }
        assert!(furigana_index("日本\tほん\t日\tに\t本\tほん\n".as_bytes()).is_err());
    }

    #[test]
    fn unihan_only_fills_missing_fields() {
        let mut rows = BTreeMap::new();
        supplement(&mut rows, "U+65E5\tkMandarin\trì\nU+65E5\tkMandarin\ttest\nU+65E5\tkTotalStrokes\t4 5\nU+1234\tkDefinition\tignore\n".as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(&rows[&'日'][0], "rì");
        assert_eq!(&rows[&'日'][3], "4");
    }
}

//! Read CZDPACK1 in order once, only when building a missing typing index.
//! Pack::from_file validates the directory. The public lookup API only does
//! point reads, but the body is consecutive, independently deflated TSV blocks.
use ccez_lang_core::dict::{Pack, SEP};
use flate2::bufread::DeflateDecoder;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom, Take};
use std::os::unix::fs::FileExt;
use std::path::Path;

struct Rows {
    body: BufReader<Take<File>>,
    block: Cursor<Vec<u8>>,
    chinese: bool,
    remaining: u64,
}

pub(crate) fn build(mut file: File, lang: &str, freq: &str, out: &Path) -> io::Result<usize> {
    Pack::from_file(file.try_clone()?)?;
    let mut end = [0; 8];
    file.read_exact_at(&mut end, file.metadata()?.len() - 8)?;
    // Lookups use positional reads, independent of this descriptor's cursor.
    file.seek(SeekFrom::Start(8))?;
    let rows = BufReader::new(Rows {
        body: BufReader::new(file.take(u64::from_le_bytes(end) - 8)),
        block: Cursor::default(),
        chinese: lang == "zh",
        remaining: 512 * 1024 * 1024,
    });
    match lang {
        "ja" => super::japanese(rows, freq, out),
        "zh" => super::chinese(rows, freq, out),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

impl Read for Rows {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.block.fill_buf()?.is_empty() && !self.body.fill_buf()?.is_empty() {
            let mut text = String::new();
            let mut decoder = DeflateDecoder::new(&mut self.body);
            let len = (&mut decoder)
                .take(8 * 1024 * 1024 + 1)
                .read_to_string(&mut text)?;
            if decoder.total_in() == 0 || len > 8 * 1024 * 1024 || !text.ends_with('\n') {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.remaining = self
                .remaining
                .checked_sub(len as u64)
                .ok_or(io::ErrorKind::InvalidData)?;
            if self.chinese {
                // CC-CEDICT groups readings and indexes a row twice if the
                // traditional and simplified spellings differ. Emit it once.
                let mut rows = Vec::new();
                for row in text.lines() {
                    let (key, values) = row.split_once('\t').ok_or(io::ErrorKind::InvalidData)?;
                    for value in values.split(SEP) {
                        if value.split(' ').nth(1) == Some(key) {
                            rows.extend_from_slice(value.as_bytes());
                            rows.push(b'\n');
                        }
                    }
                }
                self.block = Cursor::new(rows);
            } else {
                self.block = Cursor::new(text.into_bytes());
            }
        }
        self.block.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::{self, Index};
    use ccez_lang_core::dict;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    #[test]
    fn packed_and_source_converters_agree() {
        let dir = std::env::temp_dir().join(format!("keys-rows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.gz");
        let packed = dir.join("test.pack");
        let expected = dir.join("expected");
        let actual = dir.join("actual");
        let freq = "学校\n明日\n学校生\n学生\n学生会\n虫\n银行";
        for (lang, text, inputs) in [
            (
                "ja",
                "#1\t[[\"学校\"],[\"がっこう\"],1,[]]\n#2\t[[\"明日\"],[\"あした\",\"あす\"],1,[]]\n",
                ["がっこう", "あした", "あす"],
            ),
            (
                "zh",
                "學生 学生 [xue2 sheng1] /學生/\n行 行 [xing2] /行/\n行 行 [hang2] /行/\n",
                ["xuesheng", "xing", "hang"],
            ),
        ] {
            let mut zip = GzEncoder::new(File::create(&source).unwrap(), Compression::fast());
            zip.write_all(text.as_bytes()).unwrap();
            zip.finish().unwrap();
            let (count, mut rows) = if lang == "ja" {
                (
                    convert::build_japanese(&source, freq, &expected).unwrap(),
                    dict::read_tsv_gz(&source).unwrap(),
                )
            } else {
                (
                    convert::build_chinese(&source, freq, &expected).unwrap(),
                    dict::read_cedict_gz(&source).unwrap(),
                )
            };
            // Cross block boundaries, including whole blocks with no readings.
            rows.extend((0..520).map(|i| (format!("!{i}"), "0".to_owned())));
            dict::pack(rows, &packed).unwrap();
            assert_eq!(
                build(File::open(&packed).unwrap(), lang, freq, &actual).unwrap(),
                count
            );
            let a = Index::load(&actual).unwrap();
            let b = Index::load(&expected).unwrap();
            for input in inputs {
                let candidates = a.convert(input, lang == "ja");
                assert!(
                    candidates
                        .iter()
                        .any(|c| !c.reading.is_empty() || c.text == "学校" || c.text == "明日")
                );
                assert_eq!(candidates, b.convert(input, lang == "ja"));
            }
        }
        assert!(build(File::open(&source).unwrap(), "ja", freq, &actual).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

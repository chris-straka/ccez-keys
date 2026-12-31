//! Optional check against the complete JMdict and CC-CEDICT releases.
#![cfg(unix)]

use ccez_keys_core::{Engine, convert::Index};
use std::{fs, os::fd::AsRawFd, path::Path};

#[test]
#[ignore = "set CCEZ_WORDS_PACKS to a directory of dictionary sources"]
fn typing_from_installed_dictionaries() {
    let sources = std::env::var_os("CCEZ_WORDS_PACKS").unwrap();
    let dir = std::env::temp_dir().join(format!("keys-converter-{}", std::process::id()));
    let engine = Engine::new(dir.to_string_lossy().into());
    for (lang, source, examples) in [
        (
            "ja",
            "ja.tsv.gz",
            ["がっこう", "あした", "たべる", "きょうは"],
        ),
        (
            "zh",
            "cedict.txt.gz",
            ["xuesheng", "nihao", "zhongguo", "xiexie"],
        ),
    ] {
        let source = Path::new(&sources).join(source);
        let freq = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../data/words/{lang}.txt")),
        )
        .unwrap();
        let expected = dir.join("source.tsv");
        let count = if lang == "ja" {
            ccez_keys_core::convert::build_japanese(&source, &freq, &expected).unwrap()
        } else {
            ccez_keys_core::convert::build_chinese(&source, &freq, &expected).unwrap()
        };
        engine
            .install_dictionary(lang.into(), source.to_string_lossy().into())
            .unwrap();
        let pack = dir.join(format!("dict/{lang}.pack"));
        let file = fs::File::open(&pack).unwrap();
        assert!(engine.attach_dictionary(lang.into(), file.as_raw_fd()));
        assert!(engine.converter_from_pack(lang.into(), file.as_raw_fd(), freq));
        drop(file);
        fs::remove_file(pack).unwrap();
        let rows = fs::read_to_string(dir.join(format!("convert-{lang}.v2.tsv"))).unwrap();
        println!("{lang}: {count} readings");
        assert_eq!(rows.lines().count(), count);
        let reference = Index::load(&expected).unwrap();
        for text in examples {
            let converted = engine.convert(lang.into(), text.into());
            assert!(!converted.is_empty());
            assert_eq!(converted, reference.convert(text, lang == "ja"));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

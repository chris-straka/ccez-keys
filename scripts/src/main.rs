mod assets;
mod device;
mod models;
mod typing;

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{env, fs, io, path::Path, process::Command};

fn download(url: &str) -> Result<Vec<u8>> {
    let res = Command::new("curl")
        .args([
            "-q",
            "--proto",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "300",
            "--user-agent",
            "ccez-keys model fetch",
            url,
        ])
        .output()
        .context("could not run curl")?;
    ensure!(
        res.status.success(),
        "download failed for {url}: {}",
        String::from_utf8_lossy(&res.stderr).trim()
    );
    Ok(res.stdout)
}

fn hash(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn testcase(xml: &str, name: &str) -> &'static str {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return "missing";
    };
    let case = doc
        .descendants()
        .find(|n| n.has_tag_name("testcase") && n.attribute("name") == Some(name));
    match case {
        None => "missing",
        Some(n)
            if n.children()
                .any(|node| matches!(node.tag_name().name(), "failure" | "error" | "skipped")) =>
        {
            "bad"
        }
        Some(_) => "ok",
    }
}

fn field(xml: &str) -> Result<String> {
    let doc = roxmltree::Document::parse(xml)?;
    let node = doc.descendants().find(|n| {
        n.has_tag_name("node") && n.attribute("class") == Some("android.widget.EditText")
    });
    Ok(node.and_then(|n| n.attribute("text")).unwrap_or("").into())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../android/app/src/main/assets");
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["card-furigana", input] => assets::furigana(input, &assets.join("furigana.bin"))?,
        ["card-furigana", input, output] => assets::furigana(input, Path::new(output))?,
        ["inspect-data", cache] => assets::inspect(Path::new(cache), &assets.join("inspect"))?,
        ["inspect-data", cache, out] => assets::inspect(Path::new(cache), Path::new(out))?,
        ["desktop-models", out, langs @ ..] => models::models(Path::new(out), langs)?,
        ["local-contact", action @ ("status" | "set" | "clear")] => {
            device::Device::selected()?.contact(action)?
        }
        [mode @ ("type" | "phone-type"), text] => {
            typing::run(&device::Device::selected()?, mode, text)?
        }
        ["field"] => println!("{}", field(&io::read_to_string(io::stdin())?)?),
        ["current"] => {
            let status: serde_json::Value = serde_json::from_reader(io::stdin())?;
            println!(
                "{}",
                status["current"]
                    .as_str()
                    .context("missing current language")?
            );
        }
        ["testcase", file, name] => println!(
            "{}",
            testcase(&fs::read_to_string(file).unwrap_or_default(), name)
        ),
        [] | ["--help" | "help" | "-h"] => print!("{}", include_str!("../usage.txt")),
        _ => bail!("invalid arguments\n{}", include_str!("../usage.txt")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_literal_field_text() {
        assert_eq!(field(r#"<hierarchy><node text="à &amp; é&#10;旅" class="android.widget.EditText"/></hierarchy>"#).unwrap(), "à & é\n旅");
        assert_eq!(field("<hierarchy/>").unwrap(), "");
    }

    #[test]
    fn distinguish_skipped_from_passing() {
        let xml = r#"<testsuite><testcase name="a"/><testcase name="b"><skipped/></testcase></testsuite>"#;
        assert_eq!(testcase(xml, "a"), "ok");
        assert_eq!(testcase(xml, "b"), "bad");
        assert_eq!(testcase(xml, "c"), "missing");
        assert_eq!(testcase("malformed", "a"), "missing");
    }
}

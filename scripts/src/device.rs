//! Explicitly selected adb target. Never put contact data in command arguments.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    env,
    io::{self, IsTerminal, Write},
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use wait_timeout::ChildExt;

const URI: &str = "content://uk.ccez.keys.control";
const FIELDS: [(&str, &str); 7] = [
    ("dial", "Country calling code (with +)"),
    ("phone", "National number (digits only)"),
    ("street", "Street address"),
    ("city", "City"),
    ("region", "Province or state"),
    ("postal", "Postal code"),
    ("country", "Country"),
];

pub struct Device(String);

impl Device {
    pub fn selected() -> Result<Self> {
        let serial = env::var("KEYS_SERIAL")
            .ok()
            .filter(|s| !s.is_empty())
            .context("Set KEYS_SERIAL to the target device")?;
        Ok(Self(serial))
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("adb");
        cmd.args(["-s", &self.0, "shell"]).stdin(Stdio::null());
        cmd
    }

    pub fn shell(&self, args: &[&str]) -> Result<String> {
        let output = self
            .command()
            .args(args)
            .output()
            .context("could not run adb")?;
        ensure!(output.status.success(), "adb command failed");
        Ok(String::from_utf8(output.stdout)?)
    }

    pub fn call(&self, method: &str, arg: Option<&str>) -> Result<String> {
        let mut args = vec!["content", "call", "--uri", URI, "--method", method];
        if let Some(arg) = arg {
            args.extend(["--arg", arg]);
        }
        let response = self.shell(&args)?;
        let encoded = response
            .split_once("out=")
            .context("could not reach Keys control")?
            .1
            .split([',', '}', '\n', '\r'])
            .next()
            .unwrap()
            .trim();
        Ok(String::from_utf8(STANDARD.decode(encoded)?)?)
    }

    fn write_contact(&self, payload: &[u8]) -> Result<()> {
        ensure!(payload.len() <= 4096, "Contact exceeds the size limit");
        let mut child = self
            .command()
            .args([
                "-T",
                "content",
                "write",
                "--uri",
                &format!("{URI}/local-contact"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let written = child.stdin.take().unwrap().write_all(payload);
        let status = child.wait_timeout(Duration::from_secs(15))?;
        let Some(status) = status else {
            let _ = child.kill();
            child.wait()?;
            bail!("Contact write timed out");
        };
        ensure!(status.success() && written.is_ok(), "Contact write failed");
        Ok(())
    }

    pub fn contact(&self, action: &str) -> Result<()> {
        if action == "clear" {
            ensure!(
                self.call("local-contact", Some("clear"))? == "empty",
                "Could not confirm removal"
            );
            println!("Cleared");
            return Ok(());
        }
        let current = self.call("local-contact", None)?;
        if action == "status" {
            println!("{}", contact_status(&current));
            return Ok(());
        }
        ensure!(action == "set", "expected status, set or clear");
        let mut values = serde_json::Map::new();
        for (key, prompt) in FIELDS {
            let value = if io::stdin().is_terminal() {
                rpassword::prompt_password(format!("{prompt}  "))?
            } else {
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                input
            };
            let value = value.trim();
            ensure!(!value.is_empty(), "All fields are required");
            values.insert(key.into(), value.into());
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("could not create receipt"))?;
        let receipt = hex::encode(bytes);
        values.insert("receipt".into(), receipt.clone().into());
        self.write_contact(&serde_json::to_vec(&values)?)?;
        for _ in 0..20 {
            if self.call("local-contact", None)? == receipt {
                println!("Saved and verified on device");
                return Ok(());
            }
            thread::sleep(Duration::from_millis(200));
        }
        bail!("Save unconfirmed. Check the calling code and number format.")
    }
}

fn contact_status(value: &str) -> &'static str {
    match value {
        "empty" => "Empty",
        receipt
            if receipt.len() == 32
                && receipt
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')) =>
        {
            "Configured"
        }
        _ => "Unavailable",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_only_reveals_presence() {
        assert_eq!(contact_status(&"e".repeat(32)), "Configured");
        assert_eq!(contact_status(&"G".repeat(32)), "Unavailable");
        assert_eq!(contact_status("empty"), "Empty");
        assert_eq!(contact_status("bad"), "Unavailable");
    }
}

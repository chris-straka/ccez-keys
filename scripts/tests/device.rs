//! Exercise the actual CLI against a disposable, synthetic adb implementation.
#![cfg(unix)]
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};

#[test]
fn explicit_serial_and_private_stdin_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let adb = dir.path().join("adb");
    fs::write(&adb, r#"#!/bin/sh
set -eu
[ "$1" = "-s" ] && [ "$2" = "fixture" ] && [ "$3" = "shell" ] || exit 2
shift 3
case "$*" in
  "content call --uri content://uk.ccez.keys.control --method local-contact")
    if [ -s receipt ]; then value=$(/bin/cat receipt); else value=empty; fi ;;
  "content call --uri content://uk.ccez.keys.control --method local-contact --arg clear")
    : >receipt
    value=empty ;;
  "-T content write --uri content://uk.ccez.keys.control/local-contact")
    /bin/cat >payload
    /usr/bin/sed -En 's/.*"receipt":"([0-9a-f]{32})".*/\1/p' payload >receipt
    exit 0 ;;
  "content call --uri content://uk.ccez.keys.control --method keymap")
    value='[{"kind":"char","text":"日","alt":"","x":8,"y":5}]' ;;
  "input tap 8 5") echo tapped >tap; exit 0 ;;
  *) exit 2 ;;
esac
printf 'Result: Bundle[{out=%s}]\n' "$(printf '%s' "$value" | /usr/bin/base64 | /usr/bin/tr -d '\n')"
"#).unwrap();
    fs::set_permissions(&adb, fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str], input: &str, success: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_keys-tools"))
            .args(args)
            .current_dir(dir.path())
            .env("KEYS_SERIAL", "fixture")
            .env("PATH", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.success(), success, "{stderr}");
        assert!(!stdout.contains("Exemple") && !stderr.contains("Exemple"));
        stdout
    };
    assert_eq!(run(&["local-contact", "status"], "", true), "Empty\n");
    run(&["local-contact", "set"], "+0\n000\nExemple\n", false);
    assert!(!dir.path().join("payload").exists());
    assert_eq!(
        run(
            &["local-contact", "set"],
            "+0\n000\nRue Exemple\nVille\nRégion\nX\nPays\n",
            true
        ),
        "Saved and verified on device\n"
    );
    let payload: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("payload")).unwrap()).unwrap();
    assert_eq!(payload["street"], "Rue Exemple");
    assert_eq!(run(&["local-contact", "status"], "", true), "Configured\n");
    assert_eq!(run(&["local-contact", "clear"], "", true), "Cleared\n");
    run(&["type", "日"], "", true);
    assert!(dir.path().join("tap").exists());
}

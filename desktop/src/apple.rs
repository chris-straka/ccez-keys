//! Shared, bounded transport for the local Swift helper. Previews, word cards
//! and in-place translation each have their own independent session.
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use crate::worker::{TranslateError as Error, Translated, Translator};
use serde_json::{Value, json};

const PREVIEW: Duration = Duration::from_secs(4);
const MEANING: Duration = Duration::from_secs(10);

struct Session {
    child: Child,
    tx: Sender<(Value, Sender<Value>)>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Unblocks a stuck pipe in either direction. Never leave a zombie
        // or let a late reply be used for the next draft.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn spawn(command: &mut Command) -> Result<Self, Error> {
        let child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| Error::Disconnected)?;
        let (tx, rx) = mpsc::channel::<(Value, Sender<Value>)>();
        // Establish ownership before any fallible setup so Drop reaps the child.
        let mut session = Self { child, tx };
        let mut input = session.child.stdin.take().ok_or(Error::Disconnected)?;
        let mut output = BufReader::new(session.child.stdout.take().ok_or(Error::Disconnected)?);
        // Bound the entire exchange, including writes when the child stops reading.
        std::thread::Builder::new()
            .name("translator-io".into())
            .spawn(move || {
                for (request, reply) in rx {
                    let mut line = String::new();
                    if writeln!(input, "{request}").and_then(|_| input.flush()).is_err() || output.by_ref().take(1 << 20).read_line(&mut line).is_err() || line.is_empty() {
                        return;
                    }
                    let answer = serde_json::from_str(&line).unwrap_or(Value::Null);
                    if reply.send(answer).is_err() {
                        return;
                    }
                }
            })
            .map_err(|_| Error::Disconnected)?;
        Ok(session)
    }
}

#[derive(Default)]
pub struct Helper {
    session: Option<Session>,
    id: u64,
}

impl Helper {
    fn request(&mut self, mut body: Value, timeout: Duration, current: Option<&dyn Fn() -> bool>) -> Result<Value, Error> {
        if current.is_some_and(|live| !live()) {
            return Err(Error::Cancelled);
        }
        if self.session.is_none() {
            let path = std::env::current_exe().map_err(|_| Error::Disconnected)?.with_file_name("ccez-keys-translate");
            self.session = Some(Session::spawn(&mut Command::new(path))?);
        }
        self.id += 1;
        body["id"] = self.id.into();
        let (tx, rx) = mpsc::channel();
        let result = self
            .session
            .as_ref()
            .ok_or(Error::Disconnected)?
            .tx
            .send((body, tx))
            .map_err(|_| Error::Disconnected)
            .and_then(|_| wait_for_reply(rx, timeout, current))
            .and_then(|v| response(v, self.id));
        if matches!(result, Err(Error::Timeout | Error::Disconnected | Error::BadReply | Error::Cancelled)) {
            self.session = None;
        }
        result
    }

    pub fn meaning(&mut self, lang: &str, word: &str, sentence: &str, senses: &[String], explain_in: Option<&str>, current: &dyn Fn() -> bool) -> Result<String, Error> {
        let ask = json!({"meaning":{"lang":lang,"word":word,"sentence":sentence,"senses":senses,"explainIn":explain_in}});
        self.request(ask, MEANING, Some(current))?["text"].as_str().map(str::to_owned).ok_or(Error::BadReply)
    }

    pub fn translate_definition(&mut self, from: &str, target: &str, text: &str, current: &dyn Fn() -> bool) -> Result<String, Error> {
        let ask = json!({"from":from,"to":target,"text":text,"readings":false});
        self.request(ask, PREVIEW, Some(current))?["text"].as_str().map(str::to_owned).ok_or(Error::BadReply)
    }
}

// Only an outstanding word-card request needs a cancellation check. The
// caller discards the session on disconnect, so a late reply cannot leak
// into the next exchange. Sentence previews keep their single blocking wait.
fn wait_for_reply(rx: mpsc::Receiver<Value>, timeout: Duration, current: Option<&dyn Fn() -> bool>) -> Result<Value, Error> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::Timeout);
        }
        if let Some(live) = current {
            if !live() {
                return Err(Error::Cancelled);
            }
            remaining = remaining.min(Duration::from_millis(40));
        }
        match rx.recv_timeout(remaining) {
            Ok(reply) => return Ok(reply),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Disconnected),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        }
    }
}

fn response(v: Value, id: u64) -> Result<Value, Error> {
    if v["id"].as_u64() != Some(id) {
        return Err(Error::BadReply);
    }
    match &v["error"] {
        Value::String(reason) => Err(match reason.as_str() {
            "missing" => Error::Missing,
            "unsupported" => Error::Unsupported,
            "unavailable" => Error::Unavailable,
            "no definition" | "no pick" | "too long" => Error::NoDefinition,
            "bad request" => Error::BadReply,
            _ => Error::Temporary,
        }),
        Value::Null if v["text"].as_str().is_some_and(|t| !t.trim().is_empty()) => Ok(v),
        _ => Err(Error::BadReply),
    }
}

impl Translator for Helper {
    fn translate(&mut self, from: &str, to: &str, text: &str) -> Result<Translated, Error> {
        let v = self.request(json!({"from":from,"to":to,"text":text,"readings":true}), PREVIEW, None)?;
        let ruby = v["ruby"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string(), p[2].as_str().unwrap_or_default().to_string()))).collect();
        Ok((v["text"].as_str().ok_or(Error::BadReply)?.to_owned(), ruby))
    }
}

#[cfg(test)]
impl Helper {
    pub(crate) fn scripted(script: &str) -> Self {
        let session = Session::spawn(Command::new("/bin/sh").arg("-c").arg(script)).unwrap();
        Self { session: Some(session), id: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_confirmed_missing_models_are_reported() {
        for (kind, expected) in [("missing", Error::Missing), ("unsupported", Error::Unsupported), ("temporary", Error::Temporary), ("", Error::Temporary)] {
            assert_eq!(response(json!({"id": 8, "error": kind}), 8), Err(expected));
        }
        assert_eq!(response(json!({"id":8, "error":false, "text":"gare"}), 8), Err(Error::BadReply));
        assert_eq!(response(json!({"id": 7, "text":"gare"}), 8), Err(Error::BadReply));
        assert_eq!(response(json!({"id":8}), 8), Err(Error::BadReply));
    }

    #[test]
    fn card_requests_keep_specific_errors_without_echoing_helper_details() {
        let mut helper = Helper::scripted(r#"
            read -r line; echo '{"id":1,"error":"unavailable"}'
            read -r line; echo '{"id":2,"error":"no pick"}'
            read -r line; echo '{"id":3,"error":"unsupported"}'
            read -r line; echo '{"id":4,"error":"missing"}'
            read -r line; echo '{"id":5,"error":"arbitrary response body"}'
            read -r line; echo '{"id":6,"text":false}'
        "#);
        for cause in [Error::Unavailable, Error::NoDefinition] {
            assert_eq!(helper.meaning("fr", "gare", "Où est la gare ?", &[], None, &|| true), Err(cause));
        }
        for cause in [Error::Unsupported, Error::Missing, Error::Temporary, Error::BadReply] {
            assert_eq!(helper.translate_definition("fr", "ja", "gare", &|| true), Err(cause));
        }
        assert!(helper.session.is_none());
    }

    #[test]
    fn superseding_a_stalled_card_interrupts_the_wait_and_discards_its_session() {
        let mut helper = Helper::scripted("exec /bin/sleep 10");
        let checks = std::cell::Cell::new(0);
        let live = || {
            checks.set(checks.get() + 1);
            checks.get() <= 2
        };
        let result = helper.request(json!({}), Duration::from_secs(2), Some(&live));
        assert_eq!(result, Err(Error::Cancelled));
        assert!(helper.session.is_none());
    }

    #[test]
    fn timeout_crash_or_bad_reply_discard_the_process_and_allow_restart() {
        let session = |s: &str| Session::spawn(Command::new("/bin/sh").arg("-c").arg(s)).unwrap();
        for (script, cause) in [("exec /bin/sleep 10", Error::Timeout), ("exit 2", Error::Disconnected), ("echo invalide", Error::BadReply)] {
            let mut helper = Helper { session: Some(session(script)), id: 0 };
            let limit = if cause == Error::Timeout { Duration::from_millis(50) } else { PREVIEW };
            assert_eq!(helper.request(json!({}), limit, None), Err(cause));
            assert!(helper.session.is_none());
            helper.session = Some(session(r#"read -r line; echo '{"id":2,"text":"gare"}'"#));
            assert_eq!(helper.translate("de", "fr", "Bahnhof").unwrap().0, "gare");
        }
    }
}

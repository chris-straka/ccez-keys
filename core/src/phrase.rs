//! A Mac Learning phrase, separate from chat, typed previews and word sync.
//! The words server holds the Command Code key. No request or response logs.
use crate::Engine;
use reqwest::{Client, Url, redirect::Policy};
use serde_json::{Value, json};
use std::time::Duration;

impl Engine {
    /// Blocking. Check the current status and dictionary again when the
    /// worker gets to this job. A grade or sync may have overtaken the save.
    pub fn phrase_translation(&self, lang: &str, target: &str, phrase: &str) -> Option<String> {
        if !self.is_learning_phrase(lang, phrase)
            || self.default_language() != target
            || !self.word_face(lang, phrase).1.is_empty()
        {
            return None;
        }
        let server = self
            .lock()
            .settings
            .get("words.server")?
            .as_str()?
            .to_owned();
        let url = endpoint(&server)?;
        let data = json!({"lang":lang, "target":target, "phrase":phrase});
        self.learn.block_on(request(url, data))
    }
}

fn endpoint(server: &str) -> Option<Url> {
    let url = Url::parse(&format!("{}/review/phrase", server.trim_end_matches('/'))).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if (url.scheme() != "https" && !(local && url.scheme() == "http"))
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

async fn request(url: Url, data: Value) -> Option<String> {
    let http = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(12))
        .build()
        .ok()?;
    let mut response = http
        .post(url)
        .header("content-type", "application/json")
        .body(data.to_string())
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 2048 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let answer: Value = serde_json::from_slice(&bytes).ok()?;
    Some(answer["translation"].as_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_endpoint_is_the_configured_secure_server_or_localhost() {
        assert_eq!(
            endpoint("https://example.org/words/").unwrap().as_str(),
            "https://example.org/words/review/phrase"
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8010").unwrap().path(),
            "/review/phrase"
        );
        for invalid in [
            "",
            "http://example.org",
            "https://example.org/?x",
            "https://example.org/#fragment",
            "file:///tmp",
        ] {
            assert!(endpoint(invalid).is_none());
        }
    }
}

//! A receiver belongs to just one open card. Closing it or clicking another
//! occurrence drops the receiver, so a late answer can never cross cards.
use ccez_keys_core::{Engine, OccurrenceReading, WordStatus};
use std::sync::{Arc, mpsc};

pub struct Tap {
    pending: Option<mpsc::Receiver<Option<OccurrenceReading>>>,
    pub reading: Option<OccurrenceReading>,
}

pub fn indicator(status: WordStatus) -> u8 {
    match status {
        WordStatus::Learning => 1,
        WordStatus::Known => 2,
        WordStatus::New => 0,
    }
}

impl Tap {
    pub fn open(engine: &Arc<Engine>, lang: &str, term: &str, sentence: &str, start: u32, wake: fn()) -> Option<Self> {
        if !engine.words_linked() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let engine = engine.clone();
        let (lang, term, sentence) = (lang.to_owned(), term.to_owned(), sentence.to_owned());
        std::thread::spawn(move || {
            if tx.send(engine.preview_occurrence(lang, term, sentence, start)).is_ok() {
                wake();
            }
        });
        Some(Self { pending: Some(rx), reading: None })
    }

    pub fn poll(&mut self) -> Option<(String, u8)> {
        let result = match self.pending.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => None,
            Ok(r) => r,
        };
        self.pending = None;
        self.reading = result;
        Some(match &self.reading {
            Some(r) => (r.meaning.clone(), indicator(r.status)),
            None => ("—".into(), 0),
        })
    }

    pub fn ready(tap: Option<&Self>, engine: &Engine) -> bool {
        match tap {
            Some(t) => t.reading.is_some() && engine.words_linked(),
            None => !engine.words_linked(),
        }
    }
}

#[test]
fn late_and_offline_answers_cannot_supply_another_cards_gloss() {
    let channel = || {
        let (tx, rx) = mpsc::channel();
        (tx, Tap { pending: Some(rx), reading: None })
    };
    let (old, card) = channel();
    drop(card);
    let (tx, mut card) = channel();
    let reading = OccurrenceReading { word: "se sentir".into(), meaning: "feel".into(), status: WordStatus::Known };
    assert!(old.send(Some(reading.clone())).is_err());
    assert_eq!(card.poll(), None);
    tx.send(Some(reading.clone())).unwrap();
    assert_eq!(card.poll(), Some(("feel".into(), 2)));
    assert_eq!(card.reading, Some(reading));
    assert_eq!(card.poll(), None);
    let (tx, mut offline) = channel();
    tx.send(None).unwrap();
    assert_eq!(offline.poll(), Some(("—".into(), 0)));
    assert!(offline.reading.is_none());
}

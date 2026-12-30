//! Words IDs are stable across devices. The local IDs still index the
//! offline scheduler, so an import never renumbers a reviewed meaning.
use super::*;
use serde_json::{Value, json};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Link {
    rev: u64,
    token: String,
    ids: HashMap<u64, u64>,
    answered: HashMap<u64, u64>,
    dirty: bool,
    // Old clients could mark an entire pre-link snapshot dirty. Such a
    // snapshot has no editing revision, even if it now has a server token.
    #[serde(default)]
    edit_rev: Option<u64>,
}

impl Link {
    pub(super) fn mark_edited(&mut self) {
        if !self.dirty {
            self.edit_rev = Some(self.rev);
            self.dirty = true;
        }
    }

    fn linked_edit(&self) -> bool {
        self.dirty && self.rev > 0 && self.edit_rev == Some(self.rev)
    }
}

fn edits(rows: &[HomeSense], link: &Link) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                let mut v = json!(row);
                // Suggestions are server-derived metadata, never a card edit.
                v.as_object_mut().unwrap().remove("suggest_picture");
                v["sid"] = json!(link.ids.get(&row.id).copied().unwrap_or(0));
                v
            })
            .collect(),
    )
}

#[uniffi::export]
impl Engine {
    /// A separate packet for each explicit Save or Mark known. No unlinked
    /// snapshots, clock updates or guessed IDs belong on the edit endpoint.
    pub fn home_study_edits(&self) -> String {
        let words = self.learning_words();
        let local = self.senses();
        if local.unreadable {
            return "[]".into();
        }
        let deck = &local.deck;
        let mut out = vec![];
        for w in words {
            let k = head(&w.lang, &w.word);
            let Some(link) = deck.shared.get(&k).filter(|l| l.linked_edit()) else {
                continue;
            };
            let Some(rows) = deck.words.get(&k).filter(|rows| !rows.is_empty()) else {
                continue;
            };
            if deck.restored.contains(&k) {
                continue;
            }
            let mut remove: Vec<_> = link
                .ids
                .iter()
                .filter(|(id, _)| !rows.iter().any(|row| row.id == **id))
                .map(|(_, sid)| *sid)
                .collect();
            remove.sort_unstable();
            out.push(
                json!({"source":"launcher", "lang":w.lang, "word":w.word, "rev":link.rev,
                "cards":edits(rows,link), "remove":remove}),
            );
        }
        json!(out).to_string()
    }

    /// Polls contain only word identity, versions and newer secondary schedules.
    /// Primary grades continue to use /review, including the keyboard and video.
    pub fn home_study_request(&self) -> String {
        let words = self.learning_words();
        let local = self.senses();
        if local.unreadable {
            return "[]".into();
        }
        let times: Value = serde_json::from_str(&local.schedule.export()).unwrap_or_default();
        let mut out = vec![];
        for w in words {
            let k = head(&w.lang, &w.word);
            if local.deck.restored.contains(&k) {
                continue;
            }
            let rows = local
                .deck
                .words
                .get(&k)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let mut p = json!({"lang":w.lang,"word":w.word});
            if let Some(link) = local.deck.shared.get(&k).filter(|l| l.rev > 0) {
                p["rev"] = link.rev.into();
                if link.dirty && !link.linked_edit() {
                    // Fetch full rows before trusting IDs an old client guessed.
                    out.push(p);
                    continue;
                }
                p["token"] = json!(link.token);
                let mut reviews = vec![];
                for row in rows.iter().filter(|r| r.id != 0) {
                    let Some(sid) = link.ids.get(&row.id) else {
                        continue;
                    };
                    let time = &times[head(&w.lang, &slot(row.id))];
                    if time["at"].as_u64().unwrap_or(0)
                        > link.answered.get(sid).copied().unwrap_or(0)
                    {
                        reviews.push(json!({"sid":sid,"schedule":time}));
                    }
                }
                if !reviews.is_empty() {
                    p["reviews"] = Value::Array(reviews);
                }
            }
            out.push(p);
        }
        json!(out).to_string()
    }

    /// Compare the request with the latest copy under the same lock as Save.
    /// A local edit made during the round trip is never acknowledged by it.
    pub fn merge_home_study(&self, request: String, response: String) -> bool {
        let Ok(sent) = serde_json::from_str::<Vec<Value>>(&request) else {
            return false;
        };
        let Ok(groups) = serde_json::from_str::<Vec<Value>>(&response) else {
            return false;
        };
        if groups.is_empty() {
            return false;
        }
        let learning: HashSet<_> = self
            .learning_words()
            .iter()
            .map(|w| head(&w.lang, &w.word))
            .collect();
        let mut local = self.senses();
        if local.unreadable {
            return false;
        }
        let mut next = local.deck.clone();
        let mut grades = serde_json::Map::new();
        let mut changed = false;
        for g in groups {
            let (Some(lang), Some(word), Some(rev), Some(token), Some(cards)) = (
                g["lang"].as_str(),
                g["word"].as_str(),
                g["rev"].as_u64(),
                g["token"].as_str(),
                g["cards"].as_array(),
            ) else {
                continue;
            };
            let Some(p) = sent.iter().find(|p| {
                p["lang"] == lang
                    && p["word"]
                        .as_str()
                        .is_some_and(|w| w.to_lowercase() == word.to_lowercase())
            }) else {
                continue;
            };
            let Some(word) = p["word"].as_str() else {
                continue;
            };
            let k = head(lang, word);
            if !learning.contains(&k) || g["status"] != "learning" || cards.is_empty() {
                continue;
            }
            if next.restored.contains(&k) {
                continue;
            }
            let old = next.words.get(&k).map(Vec::as_slice).unwrap_or_default();
            let prior = next.shared.get(&k).cloned().unwrap_or_default();
            if rev == 0 || rev < prior.rev || prior.rev != p["rev"].as_u64().unwrap_or(0) {
                continue;
            }
            let unbound = prior.rev == 0 || (prior.dirty && !prior.linked_edit());
            let saving = p["source"] == "launcher" && p["cards"].is_array();
            // A poll can neither acknowledge nor rebase a pending save. Even
            // when the edit endpoint is unavailable, grades keep syncing.
            if prior.linked_edit() && !saving {
                for c in cards {
                    let Some(sid) = c["sid"].as_u64() else {
                        continue;
                    };
                    if let Some((&id, _)) = prior.ids.iter().find(|(_, s)| **s == sid)
                        && id != 0
                        && c["schedule"]["at"].as_u64().is_some_and(|at| at > 0)
                    {
                        grades.insert(head(lang, &slot(id)), c["schedule"].clone());
                    }
                }
                continue;
            }
            if saving && !prior.linked_edit() {
                continue;
            }
            let edited_during_sync = saving && p["cards"] != edits(old, &prior);
            // Saving unchanged rows can succeed without advancing the revision.
            if edited_during_sync && rev == prior.rev && g["conflict"] != true {
                continue;
            }
            let mut link = Link {
                rev,
                token: token.into(),
                ..Default::default()
            };
            let mut rows = vec![];
            let mut used = HashSet::new();
            let mut batch = vec![];
            let mut last = next.last_id;
            let mut waiting = next.waiting.clone();
            let mut unlock = None;
            for (i, c) in cards.iter().enumerate() {
                let Some(sid) = c["sid"].as_u64().filter(|id| *id != 0) else {
                    break;
                };
                let Ok(mut row) = serde_json::from_value::<HomeSense>(c.clone()) else {
                    break;
                };
                if row.examples.is_empty() || row.meaning.trim().is_empty() {
                    break;
                }
                let former = if unbound {
                    old.iter().find(|r| r.id != 0 && r.meaning == row.meaning)
                } else {
                    old.iter()
                        .find(|r| prior.ids.get(&r.id) == Some(&sid))
                        .or_else(|| {
                            old.get(i)
                                .filter(|r| p["cards"][i]["sid"] == 0 && r.meaning == row.meaning)
                        })
                };
                row.id = if c["primary"] == true {
                    0
                } else if let Some(r) = former {
                    r.id
                } else {
                    let Some(id) = last.checked_add(1) else { break };
                    last = id;
                    waiting.insert(id, u64::MAX);
                    id
                };
                if !used.insert(row.id) || link.answered.contains_key(&sid) {
                    break;
                }
                link.ids.insert(row.id, sid);
                let at = c["schedule"]["at"].as_u64().unwrap_or(0);
                link.answered.insert(sid, at);
                if row.id != 0 {
                    if at > 0 {
                        batch.push((head(lang, &slot(row.id)), c["schedule"].clone()));
                        waiting.remove(&row.id);
                    } else if let Some(t) = unlock {
                        if waiting.get(&row.id) == Some(&u64::MAX) {
                            waiting.insert(row.id, t);
                        }
                    }
                }
                unlock = if row.known {
                    Some(0)
                } else {
                    (at > 0).then_some(at)
                };
                rows.push(row);
            }
            if rows.len() != cards.len() || !used.contains(&0) {
                continue;
            }
            // A second save can follow our own accepted save. Only in this
            // case can it build on the returned revision. A concurrent edit
            // from another device must never be silently overwritten.
            if edited_during_sync && g["conflict"] != true && rev == prior.rev.saturating_add(1) {
                link.mark_edited();
                link.ids.retain(|id, _| old.iter().any(|r| r.id == *id));
            } else {
                let manual = !old.is_empty() && !next.generated.contains(&k);
                if old != rows
                    && ((unbound && manual) || edited_during_sync || g["conflict"] == true)
                {
                    let drafts = next.saved_drafts.entry(k.clone()).or_default();
                    if !drafts.iter().any(|v| v == old) {
                        drafts.push(old.to_vec());
                    }
                }
                for r in old {
                    if !used.contains(&r.id) {
                        waiting.remove(&r.id);
                    }
                }
                next.last_id = last;
                next.waiting = waiting;
                if old.is_empty() {
                    next.generated.insert(k.clone());
                }
                next.usage_checked.insert(k.clone());
                next.words.insert(k.clone(), rows);
                grades.extend(batch);
            }
            next.shared.insert(k, link);
            changed = true;
        }
        // A first download may already contain answers. The schedule is
        // persisted before the content, which normally creates this folder.
        let mut updated = false;
        if !grades.is_empty() {
            if std::fs::create_dir_all(self.dir.join("home-senses")).is_err() {
                return false;
            }
            let Ok(count) = local.schedule.merge(&Value::Object(grades).to_string()) else {
                return false;
            };
            updated = count > 0;
        }
        (changed && local.commit(next)) || updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WordStatus;
    #[test]
    fn one_edit_preserves_synced_siblings_and_grade_history() {
        let dir = std::env::temp_dir().join(format!("study-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = Engine::new(dir.to_string_lossy().into_owned());
        let l = || "fr".to_string();
        let w = || "louer".to_string();
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into())
            .unwrap();
        e.set_word_status(l(), w(), WordStatus::Learning);
        let mut group = json!([{"lang":"fr","word":"louer","rev":1,"status":"learning","token":"a","cards":[
          {"id":0,"sid":7,"primary":true,"meaning":"to rent","examples":[{"line":"Je loue un vélo.","translation":"I rent a bike.","focus":"to rent","form":"loue"}]},
          {"id":0,"sid":8,"primary":false,"meaning":"to praise","examples":[{"line":"On loue son courage.","translation":"We praise his courage.","focus":"","form":"loue","art":3}]}]}]);
        assert!(e.merge_home_study(e.home_study_request(), group.to_string()));
        let original = e.home_senses(l(), w())[1].clone();
        group[0]["rev"] = 2.into();
        group[0]["token"] = "b".into();
        group[0]["cards"][0]["known"] = true.into();
        group[0]["cards"][0]["examples"][0]["picture"] = 19.into();
        group[0]["cards"][1]["suggest_picture"] = true.into();
        assert!(e.merge_home_study(e.home_study_request(), group.to_string()));
        let latest = e.home_senses(l(), w());
        assert!(latest[0].known && latest[1].suggest_picture);
        e.grade_home_sense(l(), w(), original.id, Grade::Good, None)
            .unwrap();
        let request = || serde_json::from_str::<Value>(&e.home_study_request()).unwrap();
        let before = request();
        assert_eq!(before[0]["reviews"][0]["sid"], 8);
        let save = |row| e.save_home_sense(l(), w(), original.clone(), row);
        assert!(!save(latest[0].clone()));
        let mut edit = original.clone();
        edit.meaning = "to rent".into();
        assert!(!save(edit.clone()));
        edit.meaning = "to commend".into();
        assert!(save(edit));
        assert!(!save(original.clone())); // stale draft
        let saved = e.home_senses(l(), w());
        assert_eq!(saved[0], latest[0]);
        assert_eq!(
            saved[1],
            HomeSense {
                meaning: "to commend".into(),
                ..latest[1].clone()
            }
        );
        let after = request();
        assert_eq!(after[0]["reviews"], before[0]["reviews"]);
        assert!(after[0].get("cards").is_none());
        let saves: Value = serde_json::from_str(&e.home_study_edits()).unwrap();
        assert_eq!(saves[0]["source"], "launcher");
        assert!(saves[0].get("reviews").is_none());
        assert_eq!(saves[0]["cards"][0]["sid"], 7);
        assert_eq!(saves[0]["cards"][1]["sid"], 8);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_profile_accepts_an_already_graded_secondary_meaning() {
        let dir = std::env::temp_dir().join(format!("study-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = || Engine::new(dir.to_string_lossy().into_owned());
        let e = open();
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into())
            .unwrap();
        e.set_word_status("fr".into(), "louer".into(), WordStatus::Learning);
        let group = json!([{"lang":"fr","word":"louer","status":"learning","rev":1,"token":"first","cards":[
          {"id":0,"sid":4,"primary":true,"meaning":"to rent","examples":[{"line":"Je loue un vélo.","translation":"I rent a bike.","form":"loue","focus":"to rent"}]},
          {"id":0,"sid":5,"primary":false,"meaning":"to praise","suggest_picture":true,"examples":[{"line":"On loue son courage.","translation":"We praise his courage.","form":"loue","focus":"to praise"}],"schedule":{"at":100,"due":200,"step":1}}]}]);
        assert!(e.merge_home_study(e.home_study_request(), group.to_string()));
        drop(e);
        let reopened = open();
        let rows = reopened.home_senses("fr".into(), "louer".into());
        assert!(!rows[0].suggest_picture && rows[1].suggest_picture);
        assert!(
            !edits(&rows, &Link::default())
                .to_string()
                .contains("suggest_picture")
        );
        let id = rows[1].id;
        let times: Value = serde_json::from_str(&reopened.senses().schedule.export()).unwrap();
        assert_eq!(times[head("fr", &slot(id))]["at"], 100);
        assert!(!reopened.home_study_request().contains("reviews"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shared_ids_keep_secondary_grades_and_late_writes() {
        let dir = std::env::temp_dir().join(format!("shared-senses-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = Engine::new(dir.to_string_lossy().into_owned());
        let l = || "fr".to_owned();
        let w = || "voler".to_owned();
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into())
            .unwrap();
        e.set_word_status(l(), w(), WordStatus::Learning);
        let mut set = json!([{"lang":"fr","word":"voler","rev":1,"status":"learning","token":"a","usageVersion":1,"cards":[
          {"id":0,"sid":10,"meaning":"to fly","primary":true,"examples":[{"line":"Il vole.","focus":"to fly","form":"vole","translation":"He flies."}]},
          {"id":0,"sid":11,"meaning":"to steal","primary":false,"examples":[{"line":"Il vole un sac.","focus":"to steal","form":"vole","translation":"He steals a bag.","art":3}]}]}]);
        assert_eq!(e.import_home_senses(set.to_string()), 1);
        let id = e.home_senses(l(), w())[1].id;
        assert!(e.merge_home_study(e.home_study_request(), set.to_string()));
        e.grade_home_sense(l(), w(), id, Grade::Good, None).unwrap();
        let q = e.home_study_request();
        let p: Value = serde_json::from_str(&q).unwrap();
        assert_eq!(p[0]["reviews"][0]["sid"], 11);
        set[0]["cards"][1]["schedule"] = p[0]["reviews"][0]["schedule"].clone();
        assert!(e.mark_home_meaning_known(l(), w(), id));
        e.merge_home_study(q, set.to_string());
        assert!(e.home_senses(l(), w())[1].known);
        let q = e.home_study_edits();
        let p: Value = serde_json::from_str(&q).unwrap();
        assert_eq!(p[0]["cards"][1]["known"], true);
        set[0]["cards"][1]["known"] = true.into();
        set[0]["rev"] = 2.into();
        e.merge_home_study(q, set.to_string());
        assert!(!e.home_study_request().contains("reviews"));
        assert_eq!(e.home_senses(l(), w())[1].id, id);
        assert_eq!(e.home_senses(l(), w())[1].examples[0].art, Some(3));
        let _ = std::fs::remove_dir_all(dir);
    }
    fn incoming(rev: u64) -> Value {
        json!([{"lang":"fr","word":"voler","rev":rev,"status":"learning","token":"current","cards":[
            {"id":0,"sid":70,"primary":true,"meaning":"to fly","examples":[{"line":"Il vole.","translation":"He flies.","form":"vole","focus":"to fly"}]},
            {"id":0,"sid":71,"primary":false,"meaning":"to steal","examples":[{"line":"Il vole un sac.","translation":"He steals a bag.","form":"vole","focus":"to steal","picture":8}]}]}])
    }

    fn profile(label: &str) -> (PathBuf, Arc<Engine>) {
        let dir = std::env::temp_dir().join(format!("study-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = Engine::new(dir.to_string_lossy().into_owned());
        e.set_setting("languages.learning".into(), r#"["fr"]"#.into())
            .unwrap();
        e.set_word_status("fr".into(), "voler".into(), WordStatus::Learning);
        (dir, e)
    }

    #[test]
    fn a_local_card_cannot_replace_words_on_first_link() {
        let (dir, e) = profile("old");
        let mut local: HomeSense =
            serde_json::from_value(incoming(1)[0]["cards"][1].clone()).unwrap();
        local.meaning = "to take".into();
        local.examples[0].focus = local.meaning.clone();
        assert!(e.save_home_senses("fr".into(), "voler".into(), vec![local]));
        assert!(e.merge_home_study(e.home_study_request(), incoming(4).to_string()));
        let reopened = Engine::new(dir.to_string_lossy().into_owned());
        let next: Value = serde_json::from_str(&reopened.home_study_request()).unwrap();
        assert_eq!(reopened.home_study_edits(), "[]");
        assert_eq!(next[0]["token"], "current");
        assert!(next[0].get("cards").is_none());
        assert_eq!(
            reopened.senses().deck.saved_drafts[&head("fr", "voler")][0][0].meaning,
            "to take"
        );
        let rows = reopened.home_senses("fr".into(), "voler".into());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].examples[0].picture, Some(8));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_dirty_links_need_a_fresh_download_even_with_a_valid_token() {
        let (dir, e) = profile("upgrade");
        let l = || "fr".to_owned();
        let w = || "voler".to_owned();
        assert!(e.merge_home_study(e.home_study_request(), incoming(5).to_string()));
        let key = head("fr", "voler");
        {
            // Previous builds could give a local copy the latest revision
            // without ever displaying the matching cards.
            let mut local = e.senses();
            let mut next = local.deck.clone();
            next.words.get_mut(&key).unwrap().truncate(1);
            next.generated.remove(&key);
            next.shared.get_mut(&key).unwrap().dirty = true;
            assert!(local.commit(next));
        }
        let reopened = Engine::new(dir.to_string_lossy().into_owned());
        let q = reopened.home_study_request();
        let p: Value = serde_json::from_str(&q).unwrap();
        assert_eq!(reopened.home_study_edits(), "[]");
        assert_eq!(p[0], json!({"lang":"fr","word":"voler","rev":5}));
        assert!(reopened.merge_home_study(q, incoming(5).to_string()));
        assert_eq!(reopened.home_senses(l(), w()).len(), 2);
        assert!(!reopened.home_study_request().contains("cards"));
        assert_eq!(reopened.senses().deck.saved_drafts[&key][0].len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_overview_and_concurrent_edits_cannot_replace_a_newer_revision() {
        let (dir, e) = profile("concurrent");
        let l = || "fr".to_owned();
        let w = || "voler".to_owned();
        assert!(e.merge_home_study(e.home_study_request(), incoming(1).to_string()));
        let opened = e.home_senses(l(), w());
        let q = e.home_study_request();
        let mut edit = opened.clone();
        edit[0].meaning = "to soar".into();
        edit[0].examples[0].focus = "to soar".into();
        assert!(e.replace_home_senses(l(), w(), Some(opened.clone()), edit.clone()));
        let mut remote = incoming(2);
        remote[0]["cards"][1]["known"] = true.into();
        assert!(!e.merge_home_study(q, remote.to_string()));
        let queued: Value = serde_json::from_str(&e.home_study_edits()).unwrap();
        assert_eq!(queued[0]["rev"], 1);
        remote[0]["conflict"] = true.into();
        assert!(e.merge_home_study(queued.to_string(), remote.to_string()));
        assert_eq!(e.home_study_edits(), "[]");
        assert!(!e.replace_home_senses(l(), w(), Some(opened), edit.clone()));
        assert_eq!(e.senses().deck.saved_drafts[&head("fr", "voler")][0], edit);
        assert!(e.home_senses(l(), w())[1].known);
        assert!(!e.home_study_request().contains("cards"));
        assert!(!e.merge_home_study(e.home_study_request(), incoming(1).to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_acknowledgement_preserves_the_following_edit_but_a_conflict_does_not_rebase_it() {
        for conflict in [false, true] {
            let (dir, e) = profile(if conflict { "conflict" } else { "second" });
            let l = || "fr".to_owned();
            let w = || "voler".to_owned();
            assert!(e.merge_home_study(e.home_study_request(), incoming(2).to_string()));
            let mut first = e.home_senses(l(), w());
            first[0].examples[0].translation = "It flies.".into();
            assert!(e.save_home_senses(l(), w(), first.clone()));
            let request = e.home_study_edits();
            let mut second = first.clone();
            second[0].examples[0].translation = "He is flying.".into();
            assert!(e.replace_home_senses(l(), w(), Some(first), second.clone()));
            let mut response = incoming(3);
            if conflict {
                response[0]["conflict"] = true.into();
            } else {
                response[0]["cards"][0]["examples"][0]["translation"] = "It flies.".into();
            }
            assert!(e.merge_home_study(request, response.to_string()));
            let out: Value = serde_json::from_str(&e.home_study_edits()).unwrap();
            if conflict {
                assert_eq!(out, json!([]));
                assert_eq!(
                    e.senses().deck.saved_drafts[&head("fr", "voler")][0],
                    second
                );
            } else {
                assert_eq!(
                    out[0]["cards"][0]["examples"][0]["translation"],
                    "He is flying."
                );
                assert_eq!(out[0]["rev"], 3);
                assert_eq!(out[0]["cards"][1]["sid"], 71);
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn pending_edit_survives_restart_and_a_poll_but_stops_on_hold() {
        let (dir, e) = profile("queued");
        assert!(e.merge_home_study(e.home_study_request(), incoming(3).to_string()));
        let mut rows = e.home_senses("fr".into(), "voler".into());
        rows.truncate(1);
        assert!(e.save_home_senses("fr".into(), "voler".into(), rows));
        let q = e.home_study_edits();
        let pending: Value = serde_json::from_str(&q).unwrap();
        assert_eq!(pending[0]["remove"], json!([71]));
        let reopened = Engine::new(dir.to_string_lossy().into_owned());
        let poll = reopened.home_study_request();
        assert!(!poll.contains("cards") && !poll.contains("remove"));
        assert!(!reopened.merge_home_study(poll, incoming(4).to_string()));
        assert_eq!(reopened.home_study_edits(), q);
        let mut held = incoming(3);
        held[0]["conflict"] = true.into();
        held[0]["held"] = true.into();
        held[0]["holdId"] = 4.into();
        assert!(reopened.merge_home_study(q, held.to_string()));
        assert_eq!(reopened.home_study_edits(), "[]");
        assert_eq!(reopened.home_senses("fr".into(), "voler".into()).len(), 2);
        assert_eq!(
            reopened.senses().deck.saved_drafts[&head("fr", "voler")][0].len(),
            1
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_an_unchanged_overview_does_not_retry_forever() {
        let (dir, e) = profile("noop");
        let remote = incoming(4);
        assert!(e.merge_home_study(e.home_study_request(), remote.to_string()));
        let rows = e.home_senses("fr".into(), "voler".into());
        assert!(e.replace_home_senses("fr".into(), "voler".into(), Some(rows.clone()), rows));
        assert!(e.merge_home_study(e.home_study_edits(), remote.to_string()));
        assert_eq!(e.home_study_edits(), "[]");
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! Translation controls for the native keyboard menu.
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Action {
        id: String,
        title: String,
        arg: Option<String>,
    },
    Check {
        id: String,
        title: String,
        checked: bool,
        arg: Option<String>,
    },
    Radio {
        id: String,
        title: String,
        checked: bool,
        arg: Option<String>,
    },
    Submenu {
        title: String,
        items: Vec<Node>,
    },
    Sep,
    #[allow(dead_code)]
    Info {
        title: String,
    },
}

impl Node {
    pub fn to_json(&self) -> Value {
        match self {
            Node::Action { id, title, arg } => {
                let mut v = json!({ "kind": "action", "id": id, "title": title });
                if let Some(a) = arg {
                    v["arg"] = json!(a);
                }
                v
            }
            Node::Check { id, title, checked, arg } => {
                let mut v = json!({ "kind": "check", "id": id, "title": title, "checked": checked });
                if let Some(a) = arg {
                    v["arg"] = json!(a);
                }
                v
            }
            Node::Radio { id, title, checked, arg } => {
                let mut v = json!({ "kind": "radio", "id": id, "title": title, "checked": checked });
                if let Some(a) = arg {
                    v["arg"] = json!(a);
                }
                v
            }
            Node::Submenu { title, items } => {
                json!({ "kind": "submenu", "title": title, "items": items.iter().map(Node::to_json).collect::<Vec<_>>() })
            }
            Node::Sep => json!({ "kind": "sep" }),
            Node::Info { title } => json!({ "kind": "info", "title": title }),
        }
    }
}

pub struct MenuState {
    pub listening: bool,
    pub can_cycle: bool,
    pub shortcut: bool,
    pub shown: usize,
    pub readings: bool,
    pub selection: bool,
    pub speak: bool,
    pub words_on_screen: usize,
    pub words_comeback: u64,
    pub words_break: u64,
    pub words_langs: usize,
    pub words_typing: bool,
    pub words_video: bool,
    pub words_hide_shots: bool,
    pub lang_count: usize,
    pub chat_swap: bool,
    /// The preview was dragged away from the typed text (can be put back).
    pub preview_moved: bool,
    /// `(bundle, display_name, currently_quiet)`, omitted for own apps or ccez-clip.
    pub front: Option<(String, String, bool)>,
    pub missing_flags: Vec<String>,
    pub login_on: bool,
}

fn secs_words(n: u64) -> String {
    match n {
        0 => "At once".to_string(),
        1..=59 => format!("{n} s"),
        n if n % 3600 == 0 => format!("{} h", n / 3600),
        n if n % 60 == 0 => format!("{} min", n / 60),
        n => format!("{n} s"),
    }
}

/// Pure menu tree matching ccez-keys' live preferences and state.
pub fn build_menu(s: &MenuState) -> Vec<Node> {
    let shown_items =
        [1usize, 2, 4, 6, 8, 0].iter().map(|&n| Node::Radio { id: format!("shown={n}"), title: if n == 0 { "All".to_string() } else { n.to_string() }, checked: s.shown == n, arg: None }).collect();

    let mut word_vals: Vec<usize> = vec![0, 2, 4, 6, 8, 12];
    if !word_vals.contains(&s.words_on_screen) {
        let at = word_vals.iter().position(|&n| n > s.words_on_screen).unwrap_or(word_vals.len());
        word_vals.insert(at, s.words_on_screen);
    }
    let mut words_items: Vec<Node> =
        word_vals.iter().map(|&n| Node::Radio { id: format!("words.count={n}"), title: if n == 0 { "Off".to_string() } else { n.to_string() }, checked: s.words_on_screen == n, arg: None }).collect();

    let comeback_items = (1u64..=5).map(|n| Node::Radio { id: format!("words.comeback={n}"), title: format!("{n} min"), checked: s.words_comeback == n, arg: None }).collect();

    let mut break_vals: Vec<u64> = vec![0, 30, 60, 300, 900, 3600];
    if !break_vals.contains(&s.words_break) {
        let at = break_vals.iter().position(|&n| n > s.words_break).unwrap_or(break_vals.len());
        break_vals.insert(at, s.words_break);
    }
    let break_items = break_vals.iter().map(|&n| Node::Radio { id: format!("words.break={n}"), title: secs_words(n), checked: s.words_break == n, arg: None }).collect();

    let mut lang_vals: Vec<usize> = vec![0];
    for n in [1usize, 2, 3, 6] {
        if n <= s.lang_count {
            lang_vals.push(n);
        }
    }
    if !lang_vals.contains(&s.words_langs) {
        let at = lang_vals.iter().position(|&n| n > s.words_langs).unwrap_or(lang_vals.len());
        lang_vals.insert(at, s.words_langs);
    }
    let lang_items = lang_vals
        .iter()
        .map(|&n| Node::Radio { id: format!("words.langs={n}"), title: if n == 0 { "All".to_string() } else { format!("First {n}") }, checked: s.words_langs == n, arg: None })
        .collect();

    words_items.push(Node::Sep);
    words_items.push(Node::Submenu { title: "Come back in".into(), items: comeback_items });
    words_items.push(Node::Submenu { title: "Back after clearing".into(), items: break_items });
    words_items.push(Node::Submenu { title: "Languages".into(), items: lang_items });
    words_items.push(Node::Sep);
    words_items.push(Node::Check { id: "words.typing".into(), title: "While typing".into(), checked: s.words_typing, arg: None });
    words_items.push(Node::Check { id: "words.video".into(), title: "While a video plays".into(), checked: s.words_video, arg: None });
    words_items.push(Node::Check { id: "words.shots".into(), title: "Hide in screenshots".into(), checked: s.words_hide_shots, arg: None });

    let langs_title = if s.missing_flags.is_empty() { "Translation languages…".to_string() } else { format!("Translation languages… ({} missing)", s.missing_flags.join(" ")) };
    let mut settings = vec![
        Node::Check { id: "shortcut".into(), title: "Only after ⌘⌘".into(), checked: s.shortcut, arg: None },
        Node::Submenu { title: "Languages shown".into(), items: shown_items },
        Node::Check { id: "readings".into(), title: "Readings over Japanese and Chinese".into(), checked: s.readings, arg: None },
        Node::Check { id: "selection".into(), title: "Preview selected text".into(), checked: s.selection, arg: None },
        Node::Check { id: "speak".into(), title: "Pronounce words on left-click".into(), checked: s.speak, arg: None },
        Node::Check { id: "chat_swap".into(), title: "⌥⏎ Translate in place".into(), checked: s.chat_swap, arg: None },
        Node::Sep,
        Node::Action { id: "languages".into(), title: langs_title, arg: None },
    ];

    let mut items = vec![Node::Check { id: "translate".into(), title: "Translate as I type".into(), checked: s.listening, arg: None }];
    if s.listening && s.can_cycle {
        items.push(Node::Action { id: "cycle".into(), title: "Next language".into(), arg: None });
        items.push(Node::Action { id: "cycle_back".into(), title: "Previous language".into(), arg: None });
    }
    if let Some((bundle, name, is_quiet)) = &s.front
        // A saved exclusion blocks ⌘⌘ too. Keep it reachable so it can be cleared.
        && (!s.shortcut || *is_quiet)
        && !bundle.is_empty()
        && bundle != "uk.ccez.clip"
        && bundle != "uk.ccez.keys.mac"
    {
        settings.insert(1, Node::Check { id: "off_in".into(), title: format!("Off in {name}"), checked: *is_quiet, arg: Some(bundle.clone()) });
    }
    if s.preview_moved {
        // After the other settings, before the separator above "Translation languages…".
        let at = settings.len().saturating_sub(2);
        settings.insert(at, Node::Action { id: "put_preview_back".into(), title: "Put Preview Back".into(), arg: None });
    }
    items.push(Node::Submenu { title: "Translation settings".into(), items: settings });
    items.push(Node::Submenu { title: "Words on screen".into(), items: words_items });
    items.push(Node::Sep);
    items.push(Node::Action { id: "keyboard_settings".into(), title: "Open Keyboard Settings…".into(), arg: None });
    items.push(Node::Check { id: "login".into(), title: "Open at login".into(), checked: s.login_on, arg: None });
    items.push(Node::Action { id: "hide_menu_bar".into(), title: "Hide Menu Bar Icon".into(), arg: None });
    items.push(Node::Action { id: "quit".into(), title: "Quit Keys Translate".into(), arg: None });
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> MenuState {
        MenuState {
            listening: true,
            can_cycle: true,
            shortcut: true,
            shown: 6,
            readings: true,
            selection: true,
            speak: true,
            words_on_screen: 5,
            words_comeback: 2,
            words_break: 45,
            words_langs: 2,
            words_typing: true,
            words_video: false,
            words_hide_shots: true,
            lang_count: 3,
            chat_swap: true,
            preview_moved: false,
            front: Some(("com.google.antigravity".into(), "Antigravity".into(), false)),
            missing_flags: vec!["🇫🇷".into()],
            login_on: true,
        }
    }

    #[test]
    fn builds_shortcut_menu_with_custom_presets() {
        let items = build_menu(&sample_state());
        let Some(Node::Submenu { items: settings, .. }) = items.iter().find(|n| matches!(n, Node::Submenu { title, .. } if title == "Translation settings")) else {
            panic!("missing Translation settings submenu");
        };
        assert!(!settings.iter().any(|n| matches!(n, Node::Check { id, .. } if id == "off_in" || id == "copy_click")));
        assert!(settings.iter().any(|n| matches!(n, Node::Check { id, checked: true, .. } if id == "speak")));
        assert!(settings.iter().any(|n| matches!(n, Node::Action { id, title, .. } if id == "languages" && title == "Translation languages… (🇫🇷 missing)")));
        let Some(Node::Submenu { items: words, .. }) = items.iter().find(|n| matches!(n, Node::Submenu { title, .. } if title == "Words on screen")) else {
            panic!("missing Words on screen submenu");
        };
        assert!(words.iter().any(|n| matches!(n, Node::Radio { id, checked: true, .. } if id == "words.count=5")));
        let json: Vec<Value> = items.iter().map(Node::to_json).collect();
        assert_eq!(json[0]["id"], "translate");
        assert_eq!(json[0]["kind"], "check");
        assert_eq!(json[0]["title"], "Translate as I type");
        assert_eq!(json[0]["checked"], true);
        assert_eq!(json[1]["id"], "cycle");
        assert_eq!(json[1]["title"], "Next language");
        assert_eq!(json[2]["id"], "cycle_back");
        assert_eq!(json[2]["title"], "Previous language");
        assert_eq!(json[3]["items"][0]["id"], "shortcut");
        let n = json.len();
        assert_eq!(json[n - 4]["id"], "keyboard_settings");
        assert_eq!(json[n - 3]["id"], "login");
        assert_eq!(json[n - 2]["id"], "hide_menu_bar");
        assert_eq!(json[n - 2]["title"], "Hide Menu Bar Icon");
        assert_eq!(json[n - 1]["id"], "quit");
    }

    #[test]
    fn translate_as_i_type_is_unticked_when_paused() {
        let mut s = sample_state();
        s.listening = false;
        let items = build_menu(&s);
        assert!(matches!(&items[0], Node::Check { id, checked: false, .. } if id == "translate"));
    }

    #[test]
    fn cycle_only_available_with_a_live_sentence() {
        let mut s = sample_state();
        for (listening, can_cycle) in [(false, true), (true, false)] {
            s.listening = listening;
            s.can_cycle = can_cycle;
            assert!(!build_menu(&s).iter().any(|n| matches!(n, Node::Action { id, .. } if id.starts_with("cycle"))));
        }
    }

    #[test]
    fn app_exclusions_are_available_in_automatic_mode_and_can_always_be_cleared() {
        for (shortcut, blocked, visible) in [(true, false, false), (true, true, true), (false, false, true), (false, true, true)] {
            let mut s = sample_state();
            s.shortcut = shortcut;
            s.front = Some(("com.openai.chat".into(), "ChatGPT".into(), blocked));
            s.listening = false;
            let items = build_menu(&s);
            let Some(Node::Submenu { items: settings, .. }) = items.get(1) else {
                panic!("missing Translation settings submenu");
            };
            let row = settings.iter().find(|n| matches!(n, Node::Check { id, .. } if id == "off_in"));
            assert_eq!(row.is_some(), visible);
            if let Some(Node::Check { checked, arg, .. }) = row {
                assert_eq!(*checked, blocked);
                assert_eq!(arg.as_deref(), Some("com.openai.chat"));
            }
        }
    }

    #[test]
    fn omits_off_in_for_ccez_clip_and_self() {
        for pkg in ["uk.ccez.clip", "uk.ccez.keys.mac"] {
            let mut s = sample_state();
            s.shortcut = false;
            s.front = Some((pkg.into(), "App".into(), false));
            let items = build_menu(&s);
            assert!(!format!("{items:?}").contains("off_in"), "{pkg} leaked off_in");
        }
        assert_eq!(Node::Info { title: "v1".into() }.to_json(), json!({ "kind": "info", "title": "v1" }));
    }

    #[test]
    fn put_preview_back_shows_only_while_the_preview_is_dragged_away() {
        let settings = |s: &MenuState| {
            let items = build_menu(s);
            let Some(Node::Submenu { items, .. }) = items.iter().find(|n| matches!(n, Node::Submenu { title, .. } if title == "Translation settings")) else {
                panic!("missing Translation settings submenu");
            };
            items.clone()
        };
        let mut s = sample_state();
        assert!(!settings(&s).iter().any(|n| matches!(n, Node::Action { id, .. } if id == "put_preview_back")));
        s.preview_moved = true;
        let items = settings(&s);
        let at = items.iter().position(|n| matches!(n, Node::Action { id, .. } if id == "put_preview_back")).expect("missing put_preview_back");
        // Last setting, before the separator that leads to Translation languages….
        assert!(matches!(&items[at], Node::Action { title, .. } if title == "Put Preview Back"));
        assert!(matches!(items.get(at + 1), Some(Node::Sep)));
        let langs_next = items.get(at + 2).is_some_and(|n| matches!(n, Node::Action { id, .. } if id == "languages"));
        assert!(langs_next);
    }
}

//! Build one bounded shell command from numeric coordinates only.
use crate::device::Device;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{thread, time::Duration};

#[derive(Deserialize)]
struct Key {
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    alt: String,
    x: i32,
    y: i32,
}

fn read_layout(device: &Device) -> Result<Vec<Key>> {
    // The keyboard may still be opening when the test focuses the field.
    for _ in 0..10 {
        if let Ok(data) = device.call("keymap", None)
            && let Ok(keys) = serde_json::from_str::<Vec<Key>>(&data)
            && !keys.is_empty()
        {
            return Ok(keys);
        }
        thread::sleep(Duration::from_millis(500));
    }
    bail!("keyboard not up")
}

fn taps(keys: &[Key], text: &str) -> Result<String> {
    let find = |kind: &str| {
        keys.iter()
            .find(|k| k.kind == kind)
            .context("missing keyboard control")
    };
    let tap = |key: &Key| format!("input tap {} {}", key.x, key.y);
    let mut commands = Vec::new();
    for c in text.chars() {
        let key = match c {
            '‖' => {
                commands.push("sleep 0.6".into());
                continue;
            }
            '⌫' => find("backspace")?,
            '⏎' => find("enter")?,
            ' ' => find("space")?,
            _ => {
                let target = c.to_string();
                let chars = || keys.iter().filter(|k| k.kind == "char");
                if let Some(k) = chars().find(|k| k.text == target) {
                    k
                } else {
                    let lower = target.to_lowercase();
                    let k = chars()
                        .find(|k| k.alt == target)
                        .or_else(|| chars().find(|k| k.text == lower))
                        .context("character unavailable on this layout")?;
                    commands.push(tap(find("shift")?));
                    k
                }
            }
        };
        commands.push(tap(key));
    }
    Ok(commands.join("; "))
}

// Match the perf fixture's fixed QWERTY geometry, including its language
// swipe and pause markers. The active keymap may change mid-sequence.
struct Screen {
    width: f64,
    height: f64,
    density: f64,
    scale: f64,
}

impl Screen {
    fn query(device: &Device) -> Result<Self> {
        let density = device.shell(&["wm", "density"])?;
        let size = device.shell(&["wm", "size"])?;
        let dpi: u32 = density
            .split_once("density: ")
            .and_then(|(_, s)| s.lines().next())
            .context("missing density")?
            .trim()
            .parse()?;
        let (w, h) = size
            .split_once("Physical size: ")
            .and_then(|(_, s)| s.lines().next())
            .and_then(|s| s.trim().split_once('x'))
            .context("missing screen size")?;
        let scale = device
            .call("get", Some("keyboard.height"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse::<u32>())
            .transpose()?
            .unwrap_or(100);
        Ok(Self {
            width: w.parse::<u32>()? as f64,
            height: h.parse::<u32>()? as f64,
            density: dpi as f64 / 160.,
            scale: scale as f64 / 100.,
        })
    }

    fn commands(&self, text: &str) -> Result<String> {
        let d = self.density;
        let row = 44. * d * self.scale;
        let bottom = self.height - 48. * d - 6. * d;
        let side = 3. * d;
        let unit = (self.width - 2. * side) / 10.;
        let bar = (self.width - 2. * side) / 9.;
        let mut commands = Vec::new();
        for c in text.chars() {
            let (x, r) = match c {
                '!' => {
                    commands.push("sleep 0.6".into());
                    continue;
                }
                '<' => (9.25 * unit, 2),
                '^' => (0.75 * unit, 2),
                ' ' | '~' => (5. * bar, 3),
                '.' => (7.3 * bar, 3),
                ',' => (2.7 * bar, 3),
                _ => ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
                    .iter()
                    .enumerate()
                    .find_map(|(r, letters)| {
                        letters
                            .find(c)
                            .map(|i| ((i as f64 + [0.5, 1., 2.][r]) * unit, r))
                    })
                    .context("character unavailable in QWERTY fixture")?,
            };
            let x = side + x;
            let y = (bottom - (3 - r) as f64 * (row + 8. * d) - row / 2.) as i32;
            commands.push(if c == '~' {
                format!(
                    "input swipe {} {y} {} {y} 250",
                    (x - 100.) as i32,
                    (x + 120.) as i32
                )
            } else {
                format!("input tap {} {y}", x as i32)
            });
        }
        Ok(commands.join("; "))
    }
}

pub fn run(device: &Device, mode: &str, text: &str) -> Result<()> {
    ensure!(!text.is_empty(), "missing test sequence");
    let cmd = if mode == "type" {
        taps(&read_layout(device)?, text)?
    } else {
        Screen::query(device)?.commands(text)?
    };
    device.shell(&[&cmd])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn use_shift_for_alternates_and_capitals() {
        let keys:Vec<Key> = serde_json::from_str(r#"[{"kind":"char","text":"e","alt":"é","x":1,"y":2},{"kind":"shift","x":10,"y":6},{"kind":"space","x":11,"y":7}]"#).unwrap();
        assert!(taps(&keys, "É").is_err());
        assert_eq!(
            taps(&keys, "Eé‖ ").unwrap(),
            "input tap 10 6; input tap 1 2; input tap 10 6; input tap 1 2; sleep 0.6; input tap 11 7"
        );
        assert!(taps(&keys, "e;").is_err());
    }
    #[test]
    fn unchanged_qwerty_geometry() {
        let screen = Screen {
            width: 1080.,
            height: 2340.,
            density: 3.,
            scale: 1.,
        };
        assert_eq!(
            screen.commands("qz~!").unwrap(),
            "input tap 62 1644; input tap 221 1956; input swipe 499 2112 719 2112 250; sleep 0.6"
        );
    }
}

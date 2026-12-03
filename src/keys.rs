//! Key names, as written in `ppm.bind`.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const NAMED: [&str; 15] = [
    "enter",
    "esc",
    "tab",
    "shift-tab",
    "backspace",
    "delete",
    "space",
    "up",
    "down",
    "left",
    "right",
    "pageup",
    "pagedown",
    "home",
    "end",
];
/// Mouse gestures that are bound like keys.
const GESTURES: [&str; 2] = ["doubleclick", "rightclick"];

pub fn name(event: KeyEvent) -> Option<String> {
    let name = match event.code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::F(n) => format!("f{n}"),
        KeyCode::Enter => "enter".into(),
        KeyCode::Esc => "esc".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => "shift-tab".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        _ => return None,
    };
    // Windows reports AltGr, which types @ and the like, as ctrl-alt.
    let alt_gr = event
        .modifiers
        .contains(KeyModifiers::CONTROL | KeyModifiers::ALT)
        && matches!(event.code, KeyCode::Char(c) if !c.is_ascii_alphanumeric());
    // Shift is already part of the character or of the name.
    Some(if alt_gr {
        name
    } else if event.modifiers.contains(KeyModifiers::CONTROL) {
        format!("ctrl-{}", name.to_lowercase())
    } else if event.modifiers.contains(KeyModifiers::ALT) {
        format!("alt-{name}")
    } else {
        name
    })
}

/// The character a key types into a filter.
pub fn typed(key: &str) -> Option<char> {
    if key == "space" {
        return Some(' ');
    }
    let mut chars = key.chars();
    let c = chars.next()?;
    chars.next().is_none().then_some(c)
}

pub fn is_valid(key: &str) -> bool {
    let base = key
        .strip_prefix("ctrl-")
        .or_else(|| key.strip_prefix("alt-"))
        .unwrap_or(key);
    let single = {
        let mut chars = base.chars();
        chars.next().is_some_and(|c| !c.is_control() && c != ' ') && chars.next().is_none()
    };
    let function = base
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    single || function || NAMED.contains(&base) || GESTURES.contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_have_names_that_can_be_bound() {
        let event = |code, modifiers| name(KeyEvent::new(code, modifiers)).unwrap();
        assert_eq!(event(KeyCode::Char('a'), KeyModifiers::CONTROL), "ctrl-a");
        assert_eq!(event(KeyCode::Char('G'), KeyModifiers::SHIFT), "G");
        assert_eq!(event(KeyCode::BackTab, KeyModifiers::SHIFT), "shift-tab");
        for key in ["ctrl-a", "G", "shift-tab", "f5", "/", "f", "rightclick"] {
            assert!(is_valid(key), "{key}");
        }
        for key in ["", "ctrl-", "control-a", "f13", "Enter"] {
            assert!(!is_valid(key), "{key}");
        }
    }

    #[test]
    fn alt_gr_characters_type_normally() {
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let at = |c| name(KeyEvent::new(KeyCode::Char(c), altgr));
        assert_eq!(at('@').unwrap(), "@");
        assert_eq!(at('x').unwrap(), "ctrl-x");
    }
}

//! The user's mouse, wheel and keys from the panel, passed to the page as DevTools input events,
//! in the order they came (one task sends them, from a bounded queue: a burst beyond it is
//! dropped, which loses at worst a drag's moves).

use serde_json::{Value, json};

use krampsta_agent::{BrowserInput, BrowserKey, PointerPhase};

/// Inputs waiting to be sent.
pub const QUEUE: usize = 256;

/// DevTools' modifier bits.
const SHIFT: u32 = 8;
const CTRL: u32 = 2;
const META: u32 = 4;

/// The DevTools commands that do `input`, in order.
pub fn commands(input: &BrowserInput) -> Vec<(&'static str, Value)> {
    match input {
        BrowserInput::Pointer { phase, x, y, clicks } => {
            let kind = match phase {
                PointerPhase::Down => "mousePressed",
                PointerPhase::Move => "mouseMoved",
                PointerPhase::Up => "mouseReleased",
            };
            let button = if *phase == PointerPhase::Move { "none" } else { "left" };
            let buttons = u32::from(*phase != PointerPhase::Up);
            let event =
                json!({ "type": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": clicks });
            vec![("Input.dispatchMouseEvent", event)]
        }
        BrowserInput::Wheel { x, y, dx, dy } => {
            let event = json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy });
            vec![("Input.dispatchMouseEvent", event)]
        }
        BrowserInput::Key { key, shift } => keys(key, *shift),
    }
}

fn keys(key: &BrowserKey, shift: bool) -> Vec<(&'static str, Value)> {
    let modifiers = if shift { SHIFT } else { 0 };
    let press = |down: Value, up: Value| vec![("Input.dispatchKeyEvent", down), ("Input.dispatchKeyEvent", up)];
    let named = |name: &str, code: u32, text: Option<&str>| {
        let mut down = json!({ "type": if text.is_some() { "keyDown" } else { "rawKeyDown" }, "key": name,
            "code": name, "windowsVirtualKeyCode": code, "modifiers": modifiers });
        if let Some(text) = text {
            down["text"] = Value::from(text);
        }
        let up = json!({ "type": "keyUp", "key": name, "code": name, "windowsVirtualKeyCode": code, "modifiers": modifiers });
        press(down, up)
    };
    match key {
        // One character is a key, so the page hears keydown, keypress and input; more (what an
        // input method composed) goes in as text.
        BrowserKey::Text(text) if text.chars().count() == 1 => {
            let down =
                json!({ "type": "keyDown", "key": text, "text": text, "unmodifiedText": text, "modifiers": modifiers });
            let up = json!({ "type": "keyUp", "key": text, "modifiers": modifiers });
            press(down, up)
        }
        BrowserKey::Text(text) => vec![("Input.insertText", json!({ "text": text }))],
        BrowserKey::Enter => named("Enter", 13, Some("\r")),
        BrowserKey::Backspace => named("Backspace", 8, None),
        BrowserKey::Delete => named("Delete", 46, None),
        BrowserKey::Tab => named("Tab", 9, None),
        BrowserKey::Escape => named("Escape", 27, None),
        BrowserKey::Left => named("ArrowLeft", 37, None),
        BrowserKey::Right => named("ArrowRight", 39, None),
        BrowserKey::Up => named("ArrowUp", 38, None),
        BrowserKey::Down => named("ArrowDown", 40, None),
        BrowserKey::Home => named("Home", 36, None),
        BrowserKey::End => named("End", 35, None),
        BrowserKey::PageUp => named("PageUp", 33, None),
        BrowserKey::PageDown => named("PageDown", 34, None),
        BrowserKey::Command(c) => {
            let c = c.to_ascii_lowercase();
            let upper = c.to_ascii_uppercase();
            let code = u32::from(upper);
            let primary = if cfg!(target_os = "macos") { META } else { CTRL };
            let modifiers = modifiers | primary;
            let mut down = json!({ "type": "rawKeyDown", "key": c.to_string(), "code": format!("Key{upper}"),
                "windowsVirtualKeyCode": code, "modifiers": modifiers });
            // The editing command the shortcut means, which a page without a window doesn't
            // otherwise run.
            let command = match (c, shift) {
                ('a', _) => Some("selectAll"),
                ('c', _) => Some("copy"),
                ('x', _) => Some("cut"),
                ('v', _) => Some("paste"),
                ('z', false) => Some("undo"),
                ('z', true) | ('y', _) => Some("redo"),
                _ => None,
            };
            if let Some(command) = command {
                down["commands"] = json!([command]);
            }
            let up = json!({ "type": "keyUp", "key": c.to_string(), "code": format!("Key{upper}"),
                "windowsVirtualKeyCode": code, "modifiers": modifiers });
            press(down, up)
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn a_click_is_a_press_then_a_release_with_its_count() {
        let down = commands(&BrowserInput::Pointer { phase: PointerPhase::Down, x: 10.0, y: 20.0, clicks: 2 });
        assert_eq!(down[0].1["type"], "mousePressed");
        assert_eq!((down[0].1["button"].as_str(), down[0].1["clickCount"].as_u64()), (Some("left"), Some(2)));
        let up = commands(&BrowserInput::Pointer { phase: PointerPhase::Up, x: 10.0, y: 20.0, clicks: 2 });
        assert_eq!((up[0].1["type"].as_str(), up[0].1["buttons"].as_u64()), (Some("mouseReleased"), Some(0)));
        let drag = commands(&BrowserInput::Pointer { phase: PointerPhase::Move, x: 12.0, y: 20.0, clicks: 1 });
        assert_eq!((drag[0].1["button"].as_str(), drag[0].1["buttons"].as_u64()), (Some("none"), Some(1)));
    }

    #[test]
    fn the_wheel_scrolls_by_its_deltas() {
        let wheel = commands(&BrowserInput::Wheel { x: 5.0, y: 6.0, dx: 0.0, dy: 120.0 });
        assert_eq!((wheel[0].1["type"].as_str(), wheel[0].1["deltaY"].as_f64()), (Some("mouseWheel"), Some(120.0)));
    }

    #[test]
    fn typing_sends_keys_and_composed_text_goes_in_whole() {
        let a = commands(&BrowserInput::Key { key: BrowserKey::Text("a".into()), shift: false });
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].1["type"].as_str(), a[0].1["text"].as_str()), (Some("keyDown"), Some("a")));
        let composed = commands(&BrowserInput::Key { key: BrowserKey::Text("日本".into()), shift: false });
        assert_eq!(composed, [("Input.insertText", json!({ "text": "日本" }))]);
        let enter = commands(&BrowserInput::Key { key: BrowserKey::Enter, shift: true });
        assert_eq!(
            (enter[0].1["text"].as_str(), enter[0].1["modifiers"].as_u64()),
            (Some("\r"), Some(u64::from(SHIFT)))
        );
        let back = commands(&BrowserInput::Key { key: BrowserKey::Backspace, shift: false });
        assert_eq!(back[0].1["type"], "rawKeyDown");
    }

    #[test]
    fn a_shortcut_carries_its_editing_command() {
        let all = commands(&BrowserInput::Key { key: BrowserKey::Command('A'), shift: false });
        assert_eq!(all[0].1["commands"], json!(["selectAll"]));
        assert_eq!(all[0].1["windowsVirtualKeyCode"], 65);
        let redo = commands(&BrowserInput::Key { key: BrowserKey::Command('z'), shift: true });
        assert_eq!(redo[0].1["commands"], json!(["redo"]));
        let other = commands(&BrowserInput::Key { key: BrowserKey::Command('k'), shift: false });
        assert!(other[0].1.get("commands").is_none());
    }
}

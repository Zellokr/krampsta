//! A key, as the bytes a shell reads (xterm's): arrows as cursor or application sequences as the
//! program asked, a paste bracketed when it asked for that, Ctrl+letter as its control code.

use krampsta_agent::TermKey;

/// What the program running asked of the keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct Modes {
    /// Arrows as `ESC O A` (application cursor keys, as editors ask).
    pub app_cursor: bool,
    /// A paste between `ESC [200~` and `ESC [201~`.
    pub bracketed_paste: bool,
}

/// The bytes `key` sends; empty for a key that sends nothing.
pub fn bytes(key: &TermKey, modes: Modes) -> Vec<u8> {
    let cursor = |c: char| if modes.app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") }.into_bytes();
    match key {
        TermKey::Text(text) => text.as_bytes().to_vec(),
        TermKey::Paste(text) => paste(text, modes.bracketed_paste),
        TermKey::Enter => b"\r".to_vec(),
        TermKey::Backspace => b"\x7f".to_vec(),
        TermKey::Tab => b"\t".to_vec(),
        TermKey::BackTab => b"\x1b[Z".to_vec(),
        TermKey::Escape => b"\x1b".to_vec(),
        TermKey::Up => cursor('A'),
        TermKey::Down => cursor('B'),
        TermKey::Right => cursor('C'),
        TermKey::Left => cursor('D'),
        TermKey::Home => cursor('H'),
        TermKey::End => cursor('F'),
        TermKey::PageUp => b"\x1b[5~".to_vec(),
        TermKey::PageDown => b"\x1b[6~".to_vec(),
        TermKey::Insert => b"\x1b[2~".to_vec(),
        TermKey::Delete => b"\x1b[3~".to_vec(),
        TermKey::Ctrl(c) => control(*c).map(|b| vec![b]).unwrap_or_default(),
    }
}

/// Ctrl with `c`: letters to 1 … 26, and the few others terminals map.
fn control(c: char) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    match c {
        'a'..='z' => Some(c as u8 - b'a' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        _ => None,
    }
}

/// Pasted text: line ends as Enter, and when bracketed, nothing in it that could end the bracket.
fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let inner = text.replace('\x1b', "");
        format!("\x1b[200~{inner}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_follow_the_programs_mode() {
        assert_eq!(bytes(&TermKey::Up, Modes::default()), b"\x1b[A");
        assert_eq!(bytes(&TermKey::Up, Modes { app_cursor: true, ..Modes::default() }), b"\x1bOA");
    }

    #[test]
    fn control_letters_are_their_codes() {
        assert_eq!(bytes(&TermKey::Ctrl('C'), Modes::default()), [3]);
        assert_eq!(bytes(&TermKey::Ctrl('d'), Modes::default()), [4]);
        assert_eq!(bytes(&TermKey::Ctrl('['), Modes::default()), [0x1b]);
        assert!(bytes(&TermKey::Ctrl('é'), Modes::default()).is_empty());
    }

    #[test]
    fn a_paste_is_bracketed_when_asked_and_cannot_break_out() {
        let modes = Modes { bracketed_paste: true, ..Modes::default() };
        assert_eq!(bytes(&TermKey::Paste("a\nb\x1b[201~rm".into()), modes), b"\x1b[200~a\rb[201~rm\x1b[201~");
        assert_eq!(bytes(&TermKey::Paste("a\r\nb".into()), Modes::default()), b"a\rb");
    }
}

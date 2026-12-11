//! A command's output as UTF-8, also when a Windows program writes UTF-16 (little-endian, as
//! `wsl.exe` and its `bash.exe` do): read as UTF-8, every character would carry a NUL byte, the
//! text would show broken and a search for a word would miss it.
//!
//! Each pipe is decided on its own from its first bytes, as soon as they settle it (two, or four
//! when the second is a NUL): a UTF-16 byte order mark, or ASCII text with a NUL after each
//! character. Plain UTF-8 has no NUL bytes in text, so it is never taken for UTF-16, and passes
//! through untouched.

/// Bytes enough to decide when the second is a NUL: two code units.
const SNIFF_BYTES: usize = 4;

/// One pipe's bytes on their way to UTF-8.
#[derive(Default)]
pub struct Decoder {
    mode: Mode,
    /// Bytes that can't be turned yet: too few to decide, half a code unit, a high surrogate.
    held: Vec<u8>,
}

#[derive(Default)]
enum Mode {
    /// Too few bytes yet to tell: held.
    #[default]
    Undecided,
    Utf8,
    Utf16,
}

impl Decoder {
    /// The next bytes of the pipe, as UTF-8 bytes.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(chunk);
        if matches!(self.mode, Mode::Undecided) {
            // Decided as soon as it can be, so a short line (a server's address, then quiet) isn't
            // held: UTF-16 that starts with an ASCII character has a NUL second byte, so any other
            // second byte settles it at once (a byte order mark included).
            let settled = self.held.get(1).is_some_and(|b| *b != 0) || self.held.len() >= SNIFF_BYTES;
            if !settled {
                return Vec::new();
            }
            self.decide();
        }
        self.drain(false)
    }

    /// The pipe closed: whatever is held, as it is.
    pub fn finish(&mut self) -> Vec<u8> {
        if matches!(self.mode, Mode::Undecided) {
            self.decide();
        }
        self.drain(true)
    }

    fn decide(&mut self) {
        let held = &mut self.held;
        self.mode = if held.starts_with(&[0xFF, 0xFE]) {
            held.drain(..2);
            Mode::Utf16
        } else if looks_utf16(held) {
            Mode::Utf16
        } else {
            Mode::Utf8
        };
    }

    fn drain(&mut self, last: bool) -> Vec<u8> {
        let held = &mut self.held;
        match self.mode {
            Mode::Undecided | Mode::Utf8 => std::mem::take(held),
            Mode::Utf16 => {
                let mut units: Vec<u16> = held.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
                let mut keep = held.len() % 2;
                // A high surrogate's pair may be in the next chunk.
                if !last && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
                    units.pop();
                    keep += 2;
                }
                let text: String =
                    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
                let rest = held.split_off(held.len() - keep);
                *held = if last { Vec::new() } else { rest };
                let mut out = text.into_bytes();
                if last && keep % 2 == 1 {
                    out.extend_from_slice("\u{FFFD}".as_bytes());
                }
                out
            }
        }
    }
}

/// Mostly ASCII text as UTF-16LE: a NUL after nearly every character, and none before one.
fn looks_utf16(bytes: &[u8]) -> bool {
    let pairs = bytes.as_chunks::<2>().0;
    if pairs.len() < 2 {
        return false;
    }
    let ascii = pairs.iter().filter(|p| p[0] != 0 && p[1] == 0).count();
    let nul_first = pairs.iter().filter(|p| p[0] == 0).count();
    nul_first == 0 && ascii * 4 >= pairs.len() * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// `bytes` through a decoder in chunks of `size`, as UTF-8 text.
    fn decoded(bytes: &[u8], size: usize) -> String {
        let (mut decoder, mut out) = (Decoder::default(), Vec::new());
        for chunk in bytes.chunks(size) {
            out.extend(decoder.push(chunk));
        }
        out.extend(decoder.finish());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn wsl_s_utf16_message_reads_as_text_in_any_chunks() {
        // What `bash.exe` printed here with no distribution installed (Spanish Windows).
        let said = "Subsistema de Windows para Linux no tiene distribuciones instaladas.\r\n\
                    Use 'wsl.exe --list --online' para enumerar las distribuciones disponibles.\r\n";
        for size in [1, 3, 7, 8192] {
            assert_eq!(decoded(&utf16(said), size), said, "chunks of {size}");
        }
        let mut marked = vec![0xFF, 0xFE];
        marked.extend(utf16("ok 😀 ñ"));
        assert_eq!(decoded(&marked, 1), "ok 😀 ñ", "a byte order mark, a surrogate pair split across chunks");
    }

    #[test]
    fn utf8_passes_through_untouched() {
        for text in
            ["test result: ok. 12 passed\n", "error: año\n", "a", "", "日本語のテキストです。これは十分に長い。"]
        {
            assert_eq!(decoded(text.as_bytes(), 5), text);
        }
        // Binary with NUL bytes isn't mostly ASCII-and-NUL: left as it is.
        let binary =
            [0u8, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8, 0, 9, 0, 10, 0, 11, 0, 12, 0, 13, 0, 14, 0, 15, 0, 16];
        assert_eq!(Decoder::default().push(&binary), binary);
    }

    #[test]
    fn a_short_line_comes_out_at_once_without_waiting_for_more() {
        // A server that prints its address and waits: nothing more may come for a long time.
        assert_eq!(Decoder::default().push(b"A\r\n"), b"A\r\n", "UTF-8: the second byte settles it");
        assert_eq!(Decoder::default().push(&utf16("A\r\n")), b"A\r\n", "UTF-16: four bytes settle it");
        let mut marked = Decoder::default();
        assert_eq!(marked.push(&[0xFF, 0xFE]), b"", "a byte order mark alone: nothing to show yet");
        assert_eq!(marked.push(&utf16("ok")), b"ok");
        let mut one = Decoder::default();
        assert_eq!(one.push(b"A"), b"", "one byte can't tell");
        assert_eq!(one.push(b"\n"), b"A\n");
    }

    #[test]
    fn a_short_utf16_output_is_decided_when_the_pipe_ends() {
        assert_eq!(decoded(&utf16("hola\n"), 2), "hola\n");
        assert_eq!(decoded(&[b'h', 0, b'i', 0, b'!'], 1), "hi\u{FFFD}", "an odd byte at the end");
    }
}

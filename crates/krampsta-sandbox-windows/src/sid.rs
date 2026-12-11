//! Security identifiers, owned: the bytes of a SID copied out of whatever Win32 handed over.

use std::fmt;
use std::io;

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Security::{CopySid, GetLengthSid, IsValidSid, PSID};
use windows::core::{HSTRING, PWSTR};

/// A SID, in memory of its own (as `u32`s: a SID is 4-byte aligned).
pub struct Sid {
    words: Vec<u32>,
}

impl Sid {
    /// The SID that `text` (`S-1-…`) names.
    pub fn parse(text: &str) -> io::Result<Sid> {
        let mut raw = PSID::default();
        // SAFETY: `raw` receives a SID that the system allocates; it is copied and then freed.
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut raw) }
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("{text} is not a SID: {e}")))?;
        // SAFETY: `raw` is the valid SID just made.
        let sid = unsafe { Sid::copy(raw) };
        // SAFETY: `raw` was allocated by `ConvertStringSidToSidW` with `LocalAlloc`, and nothing
        // uses it after this.
        unsafe { LocalFree(Some(HLOCAL(raw.0))) };
        sid
    }

    /// A new SID of Krampsta's own, random: `S-1-5-21-` and four random numbers, as a local
    /// account's SID looks (no account has it).
    pub fn random_text() -> io::Result<String> {
        let mut bytes = [0u8; 16];
        // SAFETY: the buffer is ours and its length is the slice's.
        let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        status.ok().map_err(|e| io::Error::other(format!("no random numbers for a SID: {e}")))?;
        let n = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Ok(format!("S-1-5-21-{}-{}-{}-{}", n(0), n(4), n(8), n(12)))
    }

    /// A copy of the SID at `raw`.
    ///
    /// # Safety
    /// `raw` must point at a valid SID.
    pub(crate) unsafe fn copy(raw: PSID) -> io::Result<Sid> {
        // SAFETY: the caller promises `raw` is a SID; `IsValidSid` checks its structure.
        if !unsafe { IsValidSid(raw) }.as_bool() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a valid SID"));
        }
        // SAFETY: `raw` is a valid SID.
        let len = unsafe { GetLengthSid(raw) };
        let mut words = vec![0u32; (len as usize).div_ceil(4)];
        // SAFETY: `words` has room for `len` bytes, and `raw` is a valid SID of that length.
        unsafe { CopySid(len, PSID(words.as_mut_ptr().cast()), raw) }.map_err(io::Error::other)?;
        Ok(Sid { words })
    }

    /// This SID as Win32 takes it. Valid while `self` lives; Win32 only reads through it.
    pub fn as_psid(&self) -> PSID {
        PSID(self.words.as_ptr().cast_mut().cast())
    }
}

impl fmt::Display for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = PWSTR::null();
        // SAFETY: `self` is a valid SID; `text` receives a string the system allocates.
        if unsafe { ConvertSidToStringSidW(self.as_psid(), &mut text) }.is_err() {
            return f.write_str("S-?");
        }
        // SAFETY: on success `text` is a NUL-terminated UTF-16 string.
        let shown = unsafe { text.to_string() }.unwrap_or_default();
        // SAFETY: `text` was allocated with `LocalAlloc` and is not used after this.
        unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        f.write_str(&shown)
    }
}

impl fmt::Debug for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sid({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sid_reads_back_as_its_text() {
        let text = Sid::random_text().unwrap();
        assert_eq!(Sid::parse(&text).unwrap().to_string(), text);
        assert_ne!(Sid::random_text().unwrap(), text, "random each time");
        assert_eq!(Sid::parse("S-1-1-0").unwrap().to_string(), "S-1-1-0");
        assert!(Sid::parse("not a sid").is_err());
    }
}

//! The write-restricted token commands start with.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::{GENERIC_ALL, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GRANT_ACCESS, NO_MULTIPLE_TRUSTEE, SetEntriesInAclW, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN,
    TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, GetTokenInformation, LUA_TOKEN, NO_INHERITANCE,
    SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_PRIVILEGES, TOKEN_ADJUST_SESSIONID,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DEFAULT_DACL, TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_QUERY, TokenDefaultDacl,
    TokenGroups, WRITE_RESTRICTED,
};
use windows::Win32::Storage::FileSystem::READ_CONTROL;
use windows::Win32::System::SystemServices::SE_GROUP_LOGON_ID;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

use crate::Sid;

/// *Everyone*: what anyone may write, a command may too (the console, `NUL`, shared folders).
const EVERYONE: &str = "S-1-1-0";
/// The system account, which keeps full access to what a command creates.
const SYSTEM: &str = "S-1-5-18";
/// *Owner rights*: the owner of what a command creates gets only to read its permissions, not
/// to rewrite them.
const OWNER_RIGHTS: &str = "S-1-3-4";

/// A primary token for a command.
#[derive(Debug)]
pub struct Token(OwnedHandle);

impl Token {
    /// A copy of this process's token that writes only where one of `writers` may (or the
    /// logon session, or *Everyone*), without administrator rights or privileges.
    pub fn write_restricted(writers: &[Sid]) -> io::Result<Token> {
        let own = current_token()?;
        let logon = logon_sid(&own)?;
        let everyone = Sid::parse(EVERYONE)?;
        let restricting: Vec<SID_AND_ATTRIBUTES> = writers
            .iter()
            .chain([&logon, &everyone])
            .map(|sid| SID_AND_ATTRIBUTES { Sid: sid.as_psid(), Attributes: 0 })
            .collect();
        let mut raw = HANDLE::default();
        // SAFETY: `own` is an open token with `TOKEN_DUPLICATE`; the SIDs live until this returns
        // and `raw` receives the new token's handle.
        unsafe {
            CreateRestrictedToken(
                HANDLE(own.as_raw_handle()),
                DISABLE_MAX_PRIVILEGE | LUA_TOKEN | WRITE_RESTRICTED,
                None,
                None,
                Some(&restricting),
                &mut raw,
            )
        }
        .map_err(|e| io::Error::other(format!("could not make the restricted token: {e}")))?;
        // SAFETY: `raw` is the handle just created, owned by nobody else.
        let token = Token(unsafe { OwnedHandle::from_raw_handle(raw.0) });
        set_default_dacl(&token.0, &logon)?;
        Ok(token)
    }

    pub(crate) fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

/// This process's token, with the access a restricted copy needs.
fn current_token() -> io::Result<OwnedHandle> {
    let access = TOKEN_DUPLICATE
        | TOKEN_QUERY
        | TOKEN_ASSIGN_PRIMARY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID
        | TOKEN_ADJUST_PRIVILEGES;
    let mut raw = HANDLE::default();
    // SAFETY: the current process's pseudo-handle needs no closing; `raw` receives its token.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut raw) }.map_err(io::Error::other)?;
    // SAFETY: `raw` is the token handle just opened, owned by nobody else.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw.0) })
}

/// The logon session's SID, among the token's groups.
fn logon_sid(token: &OwnedHandle) -> io::Result<Sid> {
    let handle = HANDLE(token.as_raw_handle());
    let mut needed = 0u32;
    // SAFETY: asking for the size only (no buffer); it fails with "insufficient buffer".
    let _ = unsafe { GetTokenInformation(handle, TokenGroups, None, 0, &mut needed) };
    // `u64`s: the buffer holds pointers, so it must be aligned for them.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: `buffer` has room for `needed` bytes.
    unsafe { GetTokenInformation(handle, TokenGroups, Some(buffer.as_mut_ptr().cast()), needed, &mut needed) }
        .map_err(io::Error::other)?;
    // SAFETY: on success the buffer starts with a `TOKEN_GROUPS` and holds its `GroupCount`
    // entries, whose SIDs point into the same buffer.
    let groups = unsafe {
        let groups = &*buffer.as_ptr().cast::<TOKEN_GROUPS>();
        std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize)
    };
    for group in groups {
        if group.Attributes & SE_GROUP_LOGON_ID as u32 == SE_GROUP_LOGON_ID as u32 {
            // SAFETY: the group's SID lives in `buffer`, still alive.
            return unsafe { Sid::copy(group.Sid) };
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "this process has no logon session to confine commands to"))
}

/// What the command's own objects (its process, threads, pipes) let others do: its logon
/// session and the system everything, their owner only reading their permissions. Without
/// it they'd carry the user's SID, which a write-restricted token can't use to open them.
fn set_default_dacl(token: &OwnedHandle, logon: &Sid) -> io::Result<()> {
    let (system, owner) = (Sid::parse(SYSTEM)?, Sid::parse(OWNER_RIGHTS)?);
    let entries = [(logon, GENERIC_ALL.0), (&system, GENERIC_ALL.0), (&owner, READ_CONTROL.0)]
        .map(|(sid, access)| allow(sid, access, NO_INHERITANCE.0));
    let mut acl: *mut ACL = std::ptr::null_mut();
    // SAFETY: the entries' SIDs live until this returns; `acl` receives a new ACL.
    unsafe { SetEntriesInAclW(Some(&entries), None, &mut acl) }.ok().map_err(io::Error::other)?;
    let dacl = TOKEN_DEFAULT_DACL { DefaultDacl: acl };
    // SAFETY: `token` was opened with `TOKEN_ADJUST_DEFAULT` (it inherits the access of the
    // handle it was made from) and `dacl` points at the ACL just made.
    let set = unsafe {
        SetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenDefaultDacl,
            std::ptr::from_ref(&dacl).cast(),
            size_of::<TOKEN_DEFAULT_DACL>() as u32,
        )
    };
    // SAFETY: `acl` was allocated by `SetEntriesInAclW` with `LocalAlloc`; the token keeps its
    // own copy.
    unsafe { LocalFree(Some(HLOCAL(acl.cast()))) };
    set.map_err(|e| io::Error::other(format!("could not set the command's default permissions: {e}")))
}

/// An entry that allows `sid` `access`, with `inheritance` flags.
pub(crate) fn allow(sid: &Sid, access: u32, inheritance: u32) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: windows::Win32::Security::ACE_FLAGS(inheritance),
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: PWSTR(sid.as_psid().0.cast()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restricted_token_is_made_and_the_logon_session_found() {
        let own = current_token().unwrap();
        assert!(logon_sid(&own).unwrap().to_string().starts_with("S-1-5-5-"), "logon SIDs are S-1-5-5-x-y");
        let writer = Sid::parse(&Sid::random_text().unwrap()).unwrap();
        Token::write_restricted(&[writer]).unwrap();
    }
}

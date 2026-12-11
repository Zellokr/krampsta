//! The ACE that lets a folder's SID write in it, and in all it holds.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetEntriesInAclW, SetSecurityInfo};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, CONTAINER_INHERIT_ACE,
    DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation, OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, READ_CONTROL,
    WRITE_DAC,
};

use crate::Sid;
use crate::token::allow;

/// Read, write, run and delete: what a command does in a folder it may write in. Not
/// "delete child" on the folder: each file gets `DELETE` from the inherited ACE instead.
const WRITE: u32 = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0 | FILE_GENERIC_EXECUTE.0 | DELETE.0;
/// Folders and files inside inherit it.
const INHERITED: u32 = CONTAINER_INHERIT_ACE.0 | OBJECT_INHERIT_ACE.0;
/// An ACE that allows (`ACCESS_ALLOWED_ACE_TYPE`).
const ALLOWED: u8 = 0;

/// Lets `sid` write in `folder` and everything in it, if its DACL doesn't already: an
/// inheritable ACE, which Windows also copies to what the folder already holds (in a big
/// folder, that takes a while). True if it added one.
pub fn grant_write(folder: &Path, sid: &Sid) -> io::Result<bool> {
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL.0 | WRITE_DAC.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(folder)?;
    let dacl = Dacl::of(&file)?;
    if dacl.allows(sid) {
        return Ok(false);
    }
    let entries = [allow(sid, WRITE, INHERITED)];
    let mut acl: *mut ACL = std::ptr::null_mut();
    // SAFETY: the entry's SID and the old DACL live until this returns; `acl` receives a new ACL.
    unsafe { SetEntriesInAclW(Some(&entries), Some(dacl.acl), &mut acl) }.ok().map_err(io::Error::other)?;
    // SAFETY: `file` was opened with `WRITE_DAC`, and `acl` is the ACL just made.
    let set = unsafe {
        SetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(acl),
            None,
        )
    };
    // SAFETY: `acl` was allocated by `SetEntriesInAclW` with `LocalAlloc`, and the folder keeps a
    // copy.
    unsafe { LocalFree(Some(HLOCAL(acl.cast()))) };
    set.ok().map_err(io::Error::other)?;
    Ok(true)
}

/// A file's DACL, in the security descriptor that holds it.
struct Dacl {
    acl: *const ACL,
    descriptor: PSECURITY_DESCRIPTOR,
}

impl Dacl {
    fn of(file: &File) -> io::Result<Dacl> {
        let (mut acl, mut descriptor) = (std::ptr::null_mut(), PSECURITY_DESCRIPTOR::default());
        // SAFETY: `file` was opened with `READ_CONTROL`; `descriptor` receives a buffer the system
        // allocates, and `acl` points into it.
        unsafe {
            GetSecurityInfo(
                HANDLE(file.as_raw_handle()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut acl),
                None,
                Some(&mut descriptor),
            )
        }
        .ok()
        .map_err(io::Error::other)?;
        Ok(Dacl { acl, descriptor })
    }

    /// Whether an inheritable ACE already lets `sid` write. No DACL at all lets everyone.
    fn allows(&self, sid: &Sid) -> bool {
        if self.acl.is_null() {
            return true;
        }
        let mut info = ACL_SIZE_INFORMATION::default();
        // SAFETY: `self.acl` is a valid ACL while the descriptor lives; `info` is the size asked.
        let read = unsafe {
            GetAclInformation(
                self.acl,
                std::ptr::from_mut(&mut info).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if read.is_err() {
            return false;
        }
        (0..info.AceCount).any(|i| {
            let mut ace = std::ptr::null_mut();
            // SAFETY: `i` is below the ACL's count, and `ace` receives a pointer into the ACL.
            if unsafe { GetAce(self.acl, i, &mut ace) }.is_err() {
                return false;
            }
            // SAFETY: every ACE starts with its header.
            let header = unsafe { &*ace.cast::<ACE_HEADER>() };
            if header.AceType != ALLOWED || u32::from(header.AceFlags) & INHERITED != INHERITED {
                return false;
            }
            // SAFETY: an "allowed" ACE is an `ACCESS_ALLOWED_ACE`, its SID starting at `SidStart`.
            let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
            let ace_sid = PSID(std::ptr::from_ref(&allowed.SidStart).cast_mut().cast());
            // SAFETY: both are valid SIDs, the ACE's inside the live ACL.
            allowed.Mask & WRITE == WRITE && unsafe { EqualSid(ace_sid, sid.as_psid()) }.is_ok()
        })
    }
}

impl Drop for Dacl {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by `GetSecurityInfo` with `LocalAlloc`, and the
        // ACL inside it is not used after this.
        unsafe { LocalFree(Some(HLOCAL(self.descriptor.0))) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grant_reaches_what_the_folder_already_holds_and_is_made_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("old.txt"), "x").unwrap();
        let sid = Sid::parse(&Sid::random_text().unwrap()).unwrap();
        assert!(grant_write(dir.path(), &sid).unwrap(), "added");
        assert!(!grant_write(dir.path(), &sid).unwrap(), "already there");
        let old = File::open(dir.path().join("sub").join("old.txt")).unwrap();
        let inherited = Dacl::of(&old).unwrap();
        // Inherited by a file it isn't inheritable any more, so look for the SID itself.
        let mut info = ACL_SIZE_INFORMATION::default();
        // SAFETY: test of a live ACL, as `allows` does.
        unsafe {
            GetAclInformation(
                inherited.acl,
                std::ptr::from_mut(&mut info).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        }
        .unwrap();
        let found = (0..info.AceCount).any(|i| {
            let mut ace = std::ptr::null_mut();
            // SAFETY: as in `allows`.
            unsafe { GetAce(inherited.acl, i, &mut ace) }.unwrap();
            // SAFETY: as in `allows`.
            let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
            let ace_sid = PSID(std::ptr::from_ref(&allowed.SidStart).cast_mut().cast());
            // SAFETY: as in `allows`.
            unsafe { EqualSid(ace_sid, sid.as_psid()) }.is_ok()
        });
        assert!(found, "the file already in the folder got the ACE too");
    }
}

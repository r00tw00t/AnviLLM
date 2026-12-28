//! An app container: Windows itself keeps the programs in it from the network and from the user's
//! files. Asking a browser nicely is not enough: Edge ignored every proxy and flag. No
//! administrator is needed.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
    GetAppContainerFolderPath,
};
use windows_sys::Win32::Security::{FreeSid, PSID};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Com::CoTaskMemFree;

use super::program::wide;

const NAME: &str = "AnviLLM.PageCheck";

pub struct Container(PSID);

impl Container {
    pub fn new() -> Result<Self, String> {
        let (name, about) = (wide(NAME), wide("AnviLLM checks web pages in here, without network access"));
        let mut sid = null_mut();
        // SAFETY: the texts end with a zero, and an empty list of rights has no address.
        let result = unsafe {
            match CreateAppContainerProfile(name.as_ptr(), name.as_ptr(), about.as_ptr(), null(), 0, &mut sid) {
                0 => 0,
                // Left behind by a crash.
                _ => DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid),
            }
        };
        if result != 0 || sid.is_null() {
            return Err(format!("Windows could not create an app container for it ({result:#x})"));
        }
        Ok(Self(sid))
    }

    pub fn sid(&self) -> PSID {
        self.0
    }

    /// The only folder that programs in it can write to.
    pub fn folder(&self) -> Result<PathBuf, String> {
        let (mut text, mut path) = (null_mut(), null_mut());
        // SAFETY: both texts are given by Windows, end with a zero, and are freed once.
        unsafe {
            if ConvertSidToStringSidW(self.0, &mut text) == 0 {
                return Err("the app container has no name".to_owned());
            }
            let result = GetAppContainerFolderPath(text, &mut path);
            LocalFree(text.cast());
            if result != 0 || path.is_null() {
                return Err(format!("the app container has no folder ({result:#x})"));
            }
            let length = (0..).take_while(|&at| *path.add(at) != 0).count();
            let folder = OsString::from_wide(std::slice::from_raw_parts(path, length));
            CoTaskMemFree(path.cast());
            Ok(folder.into())
        }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: the address came from Windows and is freed once. Its programs have ended.
        unsafe {
            FreeSid(self.0);
            DeleteAppContainerProfile(wide(NAME).as_ptr());
        }
    }
}

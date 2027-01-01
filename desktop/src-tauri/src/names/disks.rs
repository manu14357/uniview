//! Which disks belong into the index: those that are built into this computer. Never a network drive, which others use too,
//! and never one that can be unplugged: Windows does not let go of a disk that is watched.

use std::path::{Path, PathBuf};

use crate::drives::{self, Kind};

pub fn roots() -> Vec<PathBuf> {
    drives::known().into_iter().filter(|drive| drive.kind == Kind::Disk && is_inside(&drive.path)).map(|drive| drive.path).collect()
}

/// The system takes a USB disk for a fixed one, and a letter that stands for a folder too.
#[cfg(windows)]
fn is_inside(root: &Path) -> bool {
    let text = root.to_string_lossy();
    let letter = text.trim_end_matches('\\');
    !stands_for_a_folder(letter) && !is_plugged_in(letter)
}

/// Made with `subst`. What is in that folder is found on its own disk, or is on a network drive.
#[cfg(windows)]
fn stands_for_a_folder(letter: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
    let name: Vec<u16> = letter.encode_utf16().chain(Some(0)).collect();
    let mut target = [0u16; 1024];
    let length = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) } as usize;
    String::from_utf16_lossy(&target[..length.min(target.len())]).starts_with(r"\??\")
}

/// Asks the disk how it is connected. That needs no rights, and wakes no disk.
#[cfg(windows)]
fn is_plugged_in(letter: &str) -> bool {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    /// `IOCTL_STORAGE_QUERY_PROPERTY`
    const ASK: u32 = 0x2d_1400;
    /// FireWire, USB, SD and MMC in `STORAGE_BUS_TYPE`.
    const PLUGS: [u32; 4] = [4, 7, 12, 13];
    /// All may go on reading, writing and removing it.
    const SHARED: u32 = 7;

    let Ok(disk) = OpenOptions::new().access_mode(0).share_mode(SHARED).open(format!(r"\\.\{letter}")) else { return false };
    // `STORAGE_PROPERTY_QUERY` for what the disk says of itself: three numbers that are 0.
    let question = [0u32; 3];
    // The beginning of `STORAGE_DEVICE_DESCRIPTOR`: the third number has whether the disk can be taken out, the eighth the plug.
    let mut answer = [0u32; 64];
    let mut length = 0;
    let is_known = unsafe {
        DeviceIoControl(
            disk.as_raw_handle(),
            ASK,
            question.as_ptr().cast(),
            std::mem::size_of_val(&question) as u32,
            answer.as_mut_ptr().cast(),
            std::mem::size_of_val(&answer) as u32,
            &mut length,
            std::ptr::null_mut(),
        )
    } != 0;
    is_known && length >= 32 && PLUGS.contains(&answer[7])
}

/// The disk of the system. What is below `/Volumes` does not say whether it can be unplugged.
#[cfg(not(windows))]
fn is_inside(root: &Path) -> bool {
    root == Path::new("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_disks_of_this_computer() {
        for root in roots() {
            assert!(root.is_absolute() && drives::kind_of(&root) == Kind::Disk, "{root:?}");
        }
    }
}

//! Ejects a volume's USB device as Safely Remove Hardware does, without admin. Explorer
//! offers no Eject for a USB SSD, which Windows calls a fixed disk.

use anyhow::{Result, bail};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_DevNode_Registry_PropertyW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_Request_Device_EjectW, CR_SUCCESS,
    PNP_VETO_TYPE, PNP_VetoTypeUnknown,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn until_nul(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

/// The (device type, disk number) a volume or disk path answers to.
fn device_number(path: &[u16]) -> Option<(u32, u32)> {
    let mut n = STORAGE_DEVICE_NUMBER {
        DeviceType: 0,
        DeviceNumber: 0,
        PartitionNumber: 0,
    };
    let mut got = 0u32;
    // SAFETY: `path` ends in NUL; access 0 only queries, and the handle is closed before returning.
    let ok = unsafe {
        let h = CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            null(),
            0,
            (&raw mut n).cast(),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut got,
            null_mut(),
        );
        CloseHandle(h);
        ok
    };
    (ok != 0).then_some((n.DeviceType, n.DeviceNumber))
}

/// Every disk present, as NUL-terminated interface paths.
fn disks() -> Result<Vec<Vec<u16>>> {
    let mut len = 0u32;
    // SAFETY: out-pointers are live locals; the buffer is `len` u16s long.
    let buf = unsafe {
        let cr = CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &GUID_DEVINTERFACE_DISK,
            null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if cr != CR_SUCCESS {
            bail!("list disks: CONFIGRET {cr}");
        }
        let mut buf = vec![0u16; len as usize];
        let cr = CM_Get_Device_Interface_ListW(
            &GUID_DEVINTERFACE_DISK,
            null(),
            buf.as_mut_ptr(),
            len,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if cr != CR_SUCCESS {
            bail!("list disks: CONFIGRET {cr}");
        }
        buf
    };
    Ok(buf
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| s.iter().copied().chain(Some(0)).collect())
        .collect())
}

/// The device node behind a disk interface path.
fn devnode(disk: &[u16]) -> Result<u32> {
    let mut id = [0u16; 512];
    let mut size = size_of_val(&id) as u32;
    let mut ty: DEVPROPTYPE = 0;
    let mut node = 0u32;
    // SAFETY: `disk` ends in NUL; `id` is `size` bytes and comes back NUL-terminated.
    unsafe {
        let cr = CM_Get_Device_Interface_PropertyW(
            disk.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut ty,
            id.as_mut_ptr().cast(),
            &mut size,
            0,
        );
        if cr != CR_SUCCESS {
            bail!("disk instance id: CONFIGRET {cr}");
        }
        let cr = CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL);
        if cr != CR_SUCCESS {
            bail!("find {}: CONFIGRET {cr}", until_nul(&id));
        }
    }
    Ok(node)
}

fn removable(node: u32) -> bool {
    let mut caps = 0u32;
    let mut len = size_of::<u32>() as u32;
    // SAFETY: `caps` is a u32 and `len` says so.
    let cr = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            CM_DRP_CAPABILITIES,
            null_mut(),
            (&raw mut caps).cast(),
            &mut len,
            0,
        )
    };
    cr == CR_SUCCESS && caps & CM_DEVCAP_REMOVABLE != 0
}

fn parent(node: u32) -> Option<u32> {
    let mut up = 0u32;
    // SAFETY: `up` is a live local.
    (unsafe { CM_Get_Parent(&mut up, node, 0) } == CR_SUCCESS).then_some(up)
}

/// Why Windows refused, in words; the veto name follows it.
fn veto_reason(veto: PNP_VETO_TYPE) -> &'static str {
    match veto {
        2 => "it is still being closed",
        3 => "an app has it open:",
        4 => "a service has it open:",
        5 => "something has a file open on it:",
        6 => "another device holds it:",
        7 => "a driver holds it:",
        12 => "this account may not eject it",
        _ => "Windows refused",
    }
}

/// (free to this user, total) bytes of the volume at `root`.
pub fn space(root: &Path) -> Result<(u64, u64)> {
    let path = wide(&root.to_string_lossy());
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `path` ends in NUL; the out-pointers are live locals, and the third may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, null_mut()) };
    if ok == 0 {
        bail!(
            "space on {}: {}",
            root.display(),
            std::io::Error::last_os_error()
        );
    }
    Ok((free, total))
}

pub fn eject(root: &Path) -> Result<()> {
    let letter = root.to_string_lossy();
    let letter = letter.trim_end_matches('\\');
    let Some(want) = device_number(&wide(&format!(r"\\.\{letter}"))) else {
        bail!("{} is not a volume on a disk", root.display());
    };
    let Some(disk) = disks()?
        .into_iter()
        .find(|d| device_number(d) == Some(want))
    else {
        bail!("no disk {} holds {}", want.1, root.display());
    };
    // The disk, or the USB storage device above it, is what Windows may remove.
    let mut node = Some(devnode(&disk)?);
    for _ in 0..4 {
        let Some(n) = node else { break };
        if removable(n) {
            let mut veto: PNP_VETO_TYPE = PNP_VetoTypeUnknown;
            let mut name = [0u16; 260];
            // SAFETY: `name` is 260 u16s; a non-null name stops Windows showing its own dialog.
            let cr = unsafe {
                CM_Request_Device_EjectW(n, &mut veto, name.as_mut_ptr(), name.len() as u32, 0)
            };
            if cr == CR_SUCCESS && veto == PNP_VetoTypeUnknown {
                return Ok(());
            }
            bail!(
                "{} was not ejected: {} {}",
                root.display(),
                veto_reason(veto),
                until_nul(&name)
            );
        }
        node = parent(n);
    }
    bail!("{} is not on a device Windows can remove", root.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_with_no_volume_is_refused() {
        let free = ('E'..='Z')
            .map(|l| format!("{l}:\\"))
            .find(|r| !Path::new(r).exists())
            .expect("a free drive letter");
        assert!(eject(Path::new(&free)).is_err());
    }

    #[test]
    fn the_system_volume_has_space() {
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let (free, total) = space(Path::new(&format!("{sys}\\"))).unwrap();
        assert!(total > 0 && free <= total, "{free} of {total}");
    }

    #[test]
    fn the_system_volume_leads_to_its_disk_node() {
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let want = device_number(&wide(&format!(r"\\.\{sys}"))).expect("system volume");
        let disk = disks()
            .unwrap()
            .into_iter()
            .find(|d| device_number(d) == Some(want))
            .expect("its disk");
        assert_ne!(devnode(&disk).unwrap(), 0);
    }
}

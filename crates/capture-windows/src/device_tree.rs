//! Walking Windows' device tree: from a device interface path to its node, from a node to
//! its parent, and reading what a node says about itself. Everything here only reads.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_IDW,
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_Address, DEVPKEY_Device_InstanceId, DEVPROPTYPE,
};
use windows::core::{GUID, PCWSTR};

/// Room for a device instance id: `MAX_DEVICE_ID_LEN` (200) and the closing NUL.
const DEVICE_ID_CAPACITY: usize = 201;

/// `text` as the NUL-terminated UTF-16 Windows functions take.
fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// One device in the tree (a `DEVINST` handle).
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeviceNode(u32);

impl DeviceNode {
    /// The device behind a device interface path (a "symbolic link" starting `\\?\`).
    pub(crate) fn of_interface(interface_path: &str) -> Option<Self> {
        let path = to_wide(interface_path);
        let mut instance_id = [0_u16; DEVICE_ID_CAPACITY];
        let mut size = size_of_val(&instance_id) as u32;
        let mut kind = DEVPROPTYPE::default();
        // SAFETY: `path` is NUL-terminated; `size` is the byte length of `instance_id`.
        let result = unsafe {
            CM_Get_Device_Interface_PropertyW(
                PCWSTR(path.as_ptr()),
                &DEVPKEY_Device_InstanceId,
                &raw mut kind,
                Some(instance_id.as_mut_ptr().cast()),
                &raw mut size,
                0,
            )
        };
        if result != CR_SUCCESS {
            return None;
        }
        Self::with_instance_id(&instance_id)
    }

    /// The node of the present device with the NUL-terminated `instance_id`.
    fn with_instance_id(instance_id: &[u16]) -> Option<Self> {
        if !instance_id.contains(&0) {
            return None;
        }
        let mut node = 0_u32;
        // SAFETY: valid out pointer; the id is NUL-terminated (checked above).
        let result = unsafe {
            CM_Locate_DevNodeW(
                &raw mut node,
                PCWSTR(instance_id.as_ptr()),
                CM_LOCATE_DEVNODE_NORMAL,
            )
        };
        (result == CR_SUCCESS).then_some(Self(node))
    }

    /// The device this one is plugged into or is a part of. `None` at the top of the tree.
    pub(crate) fn parent(self) -> Option<Self> {
        let mut parent = 0_u32;
        // SAFETY: valid out pointer; a stale node only returns an error.
        let result = unsafe { CM_Get_Parent(&raw mut parent, self.0, 0) };
        (result == CR_SUCCESS).then_some(Self(parent))
    }

    /// The device's address on its bus; for a USB device, the number of its hub port.
    pub(crate) fn address(self) -> Option<u32> {
        let mut address = 0_u32;
        let mut size = size_of::<u32>() as u32;
        let mut kind = DEVPROPTYPE::default();
        // SAFETY: `size` is the byte length of `address`.
        let result = unsafe {
            CM_Get_DevNode_PropertyW(
                self.0,
                &DEVPKEY_Device_Address,
                &raw mut kind,
                Some((&raw mut address).cast()),
                &raw mut size,
                0,
            )
        };
        (result == CR_SUCCESS && size as usize == size_of::<u32>()).then_some(address)
    }

    /// The path of this device's first interface of `class`, NUL-terminated, or `None` if it
    /// offers none.
    pub(crate) fn interface_path(self, class: &GUID) -> Option<Vec<u16>> {
        let mut instance_id = [0_u16; DEVICE_ID_CAPACITY];
        // SAFETY: the function writes at most the length of the slice.
        if unsafe { CM_Get_Device_IDW(self.0, &mut instance_id, 0) } != CR_SUCCESS {
            return None;
        }
        first_interface_path(class, PCWSTR(instance_id.as_ptr()))
    }
}

/// The first present interface of `class` that belongs to the device `instance_id`.
fn first_interface_path(class: &GUID, instance_id: PCWSTR) -> Option<Vec<u16>> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    let mut length = 0_u32;
    // SAFETY: valid pointers; `instance_id` is NUL-terminated and outlives the call.
    let result =
        unsafe { CM_Get_Device_Interface_List_SizeW(&raw mut length, class, instance_id, flags) };
    if result != CR_SUCCESS {
        return None;
    }
    let mut list = vec![0_u16; length as usize];
    // SAFETY: as above; the function writes at most the length of `list`.
    let result = unsafe { CM_Get_Device_Interface_ListW(class, instance_id, &mut list, flags) };
    if result != CR_SUCCESS {
        return None;
    }
    first_of_list(&list)
}

/// The first string of a list of NUL-terminated strings that ends with an empty one.
fn first_of_list(list: &[u16]) -> Option<Vec<u16>> {
    let end = list.iter().position(|&unit| unit == 0).filter(|&end| end > 0)?;
    Some(list[..=end].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_string_of_a_list_keeps_its_terminator() {
        assert_eq!(first_of_list(&[65, 66, 0, 67, 0, 0]), Some(vec![65, 66, 0]));
        assert_eq!(first_of_list(&[0]), None);
        assert_eq!(first_of_list(&[]), None);
    }

    #[test]
    fn an_unknown_interface_path_has_no_node() {
        assert!(DeviceNode::of_interface("dev.portacap.fake-device").is_none());
    }
}

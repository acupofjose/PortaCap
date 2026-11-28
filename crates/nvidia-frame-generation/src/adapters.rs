//! Asks DirectX for the computer's graphics cards.

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
};
use windows::core::Interface;

use crate::GraphicsCard;

/// The graphics cards DirectX lists. Empty if it cannot be asked.
pub fn graphics_cards() -> Vec<GraphicsCard> {
    // SAFETY: a plain constructor; the returned object is reference counted by `windows`.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    (0..)
        // SAFETY: any index may be asked for; past the last one the call fails.
        .map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok())
        .filter_map(|adapter| describe(&adapter))
        .collect()
}

fn describe(adapter: &IDXGIAdapter1) -> Option<GraphicsCard> {
    // SAFETY: the adapter is valid, and the call only fills in a description.
    let description = unsafe { adapter.GetDesc1() }.ok()?;
    // For this one interface the call also reports the driver's version.
    // <https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgiadapter-checkinterfacesupport>
    // SAFETY: the interface identifier is a constant that outlives the call.
    let version = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok();
    let name = description.Description;
    let length = name.iter().position(|&unit| unit == 0).unwrap_or(name.len());
    Some(GraphicsCard {
        name: String::from_utf16_lossy(&name[..length]).trim().to_string(),
        vendor_id: description.VendorId,
        device_id: description.DeviceId,
        windows_driver_version: version.and_then(|version| u64::try_from(version).ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "prints this computer's graphics cards"]
    fn print_this_computers_cards() {
        for card in graphics_cards() {
            println!("{card:x?}");
        }
        println!("{:?}", crate::card_advice(&graphics_cards()));
    }
}

//! Tells the app when a camera or capture device is plugged in or out.
//!
//! Windows calls back on a thread-pool thread for every arrival or removal of a device that
//! offers the camera interface (`KSCATEGORY_VIDEO_CAMERA`). The app then lists devices
//! again on its own background thread, which keeps this side simple.

use std::ffi::c_void;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification, CM_Unregister_Notification,
    CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::core::GUID;

/// `KSCATEGORY_VIDEO_CAMERA`: the device interface class of cameras and capture sticks.
const VIDEO_CAMERA_INTERFACE: GUID = GUID::from_u128(0xe5323777_f976_4f5b_9b55_b94699c46e44);

/// What the notification calls; boxed twice so one thin pointer can be the context.
type ChangeCallback = Box<dyn Fn() + Send + Sync>;

/// Watches for devices coming and going while it lives.
pub struct HotplugWatcher {
    registration: Option<HCMNOTIFICATION>,
    callback: *mut ChangeCallback,
}

impl HotplugWatcher {
    /// Starts watching. `on_change` runs on a Windows thread-pool thread after each arrival
    /// or removal, so keep it short (send a message). If Windows refuses the registration,
    /// the reason is logged and devices are only found when the app lists them.
    pub fn start(on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let boxed: ChangeCallback = Box::new(on_change);
        let callback = Box::into_raw(Box::new(boxed));
        let mut filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            ..Default::default()
        };
        filter.u.DeviceInterface.ClassGuid = VIDEO_CAMERA_INTERFACE;
        let mut handle = HCMNOTIFICATION::default();
        // SAFETY: `filter` is fully set up; `callback` stays valid until after the
        // registration is removed in `drop`, which waits for running callbacks.
        let result = unsafe {
            CM_Register_Notification(
                &raw const filter,
                Some(callback.cast_const().cast::<c_void>()),
                Some(on_device_change),
                &raw mut handle,
            )
        };
        let registration = (result == CR_SUCCESS).then_some(handle);
        if registration.is_none() {
            tracing::warn!(code = result.0, "cannot watch for capture devices being plugged in");
        }
        Self { registration, callback }
    }
}

impl Drop for HotplugWatcher {
    fn drop(&mut self) {
        if let Some(handle) = self.registration.take() {
            // SAFETY: `handle` is our live registration. Unregistering waits for callbacks
            // that are running, so none can use `callback` after this returns.
            let _ = unsafe { CM_Unregister_Notification(handle) };
        }
        // SAFETY: `callback` came from `Box::into_raw` in `start` and nothing uses it any
        // more (see above); it is freed exactly once.
        drop(unsafe { Box::from_raw(self.callback) });
    }
}

/// Called by Windows for every device-interface event of the camera class.
unsafe extern "system" fn on_device_change(
    _registration: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _event: *const CM_NOTIFY_EVENT_DATA,
    _event_size: u32,
) -> u32 {
    let is_change = action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
        || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL;
    if is_change && !context.is_null() {
        // SAFETY: `context` is the `ChangeCallback` pointer passed at registration, which
        // lives until the registration is removed.
        let callback = unsafe { &*context.cast::<ChangeCallback>() };
        callback();
    }
    ERROR_SUCCESS.0
}

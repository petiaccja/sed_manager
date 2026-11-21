//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashSet;
use std::path::PathBuf;

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;

use crate::Error;
use crate::application::command::{DeviceListCommand, DeviceListContext};
use crate::application::update::{UpdateContext, UpdateDevice, UpdateDeviceList};
use crate::associative_model::AssociativeModel;

//------------------------------------------------------------------------------
// Commands
//------------------------------------------------------------------------------

/// Get a fresh list of storage devices on the host. Newly attached devices are
/// opened, detached devices are closed.
pub struct ScanDevices;

impl DeviceListCommand for ScanDevices {
    async fn run(self, ctx: &mut DeviceListContext<'_>) {
        let mut latest: HashSet<PathBuf> = match ctx.list_devices().await {
            Ok(paths) => paths.into_iter().collect(),
            Err(err) => return ctx.update(ScanFailed(err)).await,
        };

        // The paths must be losslessly converted to Slint strings because
        // they are used as keys.
        let non_unicode: Vec<_> = latest.extract_if(|path| path.to_str().is_none()).collect();

        // Insert virtual device in debug mode, or when explicitly requested (e.g. by tests).
        #[cfg(not(any(debug_assertions, feature = "virtual_device")))]
        {
            use sed_manager::VIRTUAL_DEVICE_DIR;
            latest.retain(|path| !path.parent().is_some_and(|dir| dir == VIRTUAL_DEVICE_DIR));
        };

        for path in ctx.known_devices() {
            if !latest.contains(&path) {
                ctx.close(&path).await;
                ctx.update(DeviceRemoved(path)).await;
            }
        }

        for path in latest {
            if ctx.is_known(&path) {
                continue;
            }
            ctx.update(DeviceAdded(path.clone())).await;
            if let Err(err) = ctx.open(path.clone()).await {
                ctx.update_device(path, OpenFailed(err)).await;
            }
        }

        if !non_unicode.is_empty() {
            ctx.update(NonUnicodeDevicesIgnored(non_unicode)).await;
        }
    }
}

/// Close the device and remove it from the list.
pub struct CloseDevice(pub PathBuf);

impl DeviceListCommand for CloseDevice {
    async fn run(self, ctx: &mut DeviceListContext<'_>) {
        ctx.close(&self.0).await;
        ctx.update(DeviceRemoved(self.0)).await;
    }
}

//------------------------------------------------------------------------------
// Updates
//------------------------------------------------------------------------------

pub struct DeviceAdded(PathBuf);

impl UpdateDeviceList for DeviceAdded {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        let path_str = self.0.to_string_lossy().to_shared_string();
        let idle = ui::Status { outcome: ui::Outcome::Idle, ..Default::default() };
        let device = ui::Device {
            identity: ui::Identity { path: path_str, status: idle.clone(), ..Default::default() },
            discovery: ui::Discovery { status: idle, ..Default::default() },
            ..Default::default()
        };
        devices.insert(self.0, device);
    }
}

pub struct DeviceRemoved(PathBuf);

impl UpdateDeviceList for DeviceRemoved {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        devices.remove(&self.0);
    }
}

pub struct ScanFailed(Error);

impl UpdateDeviceList for ScanFailed {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, _devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        ctx.error("Could not update device list", self.0);
    }
}

pub struct NonUnicodeDevicesIgnored(Vec<PathBuf>);

impl UpdateDeviceList for NonUnicodeDevicesIgnored {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, _devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        for path in self.0 {
            let path = path.to_string_lossy();
            ctx.warning(
                "Device ignored",
                format!("Device paths must be valid unicode strings. The device {path} will be ignored"),
            );
        }
    }
}

pub struct OpenFailed(Error);

impl UpdateDevice for OpenFailed {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, device: &mut ui::Device, _device_spec: Option<&DeviceSpec>) {
        device.identity.status = ui::Status { outcome: ui::Outcome::Error, message: self.0.to_shared_string() };
    }
}

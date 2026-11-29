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
use crate::application::device_list_updates::{AddDevice, RemoveDevice};
use crate::application::device_updates::SetDeviceStatus;
use crate::application::general_updates::{NextCommand, Toast};
use crate::application::setup_session_commands::Discover;
use crate::associative_model::AssociativeModel;
use crate::command_::{
    Command, DeviceExecutor, DeviceListCommand, DeviceListContext, IntoDeviceUpdate as _, Update, UpdateContext,
    UpdateDevice, UpdateDeviceList,
};
use crate::ui_conv::IntoBackend;

/// Get a fresh list of storage devices on the host. Newly attached devices are
/// opened, detached devices are closed.
pub struct ScanDevices;

impl DeviceListCommand for ScanDevices {
    async fn run(self, ctx: &mut DeviceListContext<'_>) {
        // Get a fresh list of device paths.
        let mut paths: HashSet<_> = match ctx.host().list_devices().await {
            Ok(paths) => paths.into_iter().collect(),
            Err(err) => {
                ctx.update(Toast::error("Scanning for devices failed", err)).await;
                return;
            }
        };

        // Filter non-unicode devices.
        for non_unicode in paths.extract_if(|path| path == path.to_string_lossy().as_ref()) {
            let non_unicode = non_unicode.to_string_lossy();
            ctx.update(Toast::warning(
                "Non-unicode device path ignored",
                format!("The device {non_unicode} has a non-unicode path, which is not supported"),
            ))
            .await;
        }

        // Filter virtual devices in release builds.
        #[cfg(not(any(debug_assertions, feature = "virtual_device")))]
        {
            use sed_manager::VIRTUAL_DEVICE_DIR;
            new_paths.retain(|path| !path.parent().is_some_and(|dir| dir == VIRTUAL_DEVICE_DIR));
        };

        // Remove devices that no longer show up.
        let removed: Vec<_> = ctx.device_list().extract_if(|path, _| paths.contains(path)).collect();
        for (path, exec) in removed {
            if let Some(exec) = exec {
                exec.close().await;
            }
            ctx.update(RemoveDevice(path)).await;
        }

        // Add devices that have newly appeared.
        let added: Vec<_> = paths.into_iter().filter(|path| ctx.device_list().contains_key(path)).collect();
        for path in added {
            match ctx.host().open_device(&path).await {
                Ok(device) => {
                    let runtime = ctx.runtime();
                    let update_tx = ctx.update_tx();
                    ctx.device_list()
                        .insert(path.clone(), Some(DeviceExecutor::new(runtime, path.clone(), device, update_tx)));
                    ctx.update(
                        SetDeviceStatus(ui::Status { outcome: ui::Outcome::Success, ..Default::default() })
                            .into_update(path.clone()),
                    )
                    .await;
                    ctx.update(NextCommand(Command::Tper(path, Box::new(Discover)))).await;
                }
                Err(err) => {
                    ctx.device_list().insert(path.clone(), None);
                    ctx.update(
                        SetDeviceStatus(ui::Status { message: err.to_shared_string(), outcome: ui::Outcome::Error })
                            .into_update(path),
                    )
                    .await;
                }
            }
        }
    }
}

/// Close the device and remove it from the list.
pub struct CloseDevice(pub PathBuf);

impl DeviceListCommand for CloseDevice {
    async fn run(self, ctx: &mut DeviceListContext<'_>) {
        if let Some(maybe_exec) = ctx.device_list().remove(&self.0) {
            if let Some(exec) = maybe_exec {
                exec.close().await;
            }
            ctx.update(RemoveDevice(self.0)).await;
        }
    }
}

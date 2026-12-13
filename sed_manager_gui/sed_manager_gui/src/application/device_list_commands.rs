//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashSet;
use std::path::PathBuf;

use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;
use tracing::{Instrument as _, info_span, instrument};

use crate::application::device_list_updates::{add_device, remove_device};
use crate::application::device_updates::{set_identity, set_security_providers, set_status};
use crate::application::general_updates::{toast_error, toast_warning};
use crate::application::setup_session_commands::get_features;
use crate::application::tper_commands::discover;
use crate::command_::{Command, DeviceExecutor, DeviceListContext};
use crate::ui_conv::IntoUi;

/// Get a fresh list of storage devices on the host. Newly attached devices are
/// opened, detached devices are closed.
#[instrument(skip(ctx))]
pub async fn scan_devices(mut ctx: DeviceListContext<'_>) {
    // Get a fresh list of device paths.
    let mut paths: HashSet<_> = match ctx.host().list_devices().await {
        Ok(paths) => paths.into_iter().collect(),
        Err(err) => {
            ctx.update_general(move |ctx| toast_error(ctx, "Scanning for devices failed", err)).await;
            return;
        }
    };

    // Filter non-unicode devices.
    for non_unicode in paths.extract_if(|path| path != path.to_string_lossy().as_ref()) {
        let non_unicode = non_unicode.to_string_lossy().to_string();
        ctx.update_general(move |ctx| {
            toast_warning(
                ctx,
                "Non-unicode device path ignored",
                format!("The device {non_unicode} has a non-unicode path, which is not supported"),
            )
        })
        .await;
    }

    // Filter virtual devices in release builds.
    #[cfg(not(any(debug_assertions, feature = "virtual_device")))]
    {
        use sed_manager::VIRTUAL_DEVICE_DIR;
        paths.retain(|path| !path.parent().is_some_and(|dir| dir == VIRTUAL_DEVICE_DIR));
    };

    // Remove devices that no longer show up.
    let removed: Vec<_> = ctx.device_list().extract_if(|path, _| !paths.contains(path)).collect();
    for (path, exec) in removed {
        if let Some(exec) = exec {
            exec.close().await;
        }
        ctx.update_device_list(move |ctx| remove_device(ctx, path)).await;
    }

    // Add devices that have newly appeared.
    let added: Vec<_> = paths.into_iter().filter(|path| !ctx.device_list().contains_key(path)).collect();
    for path in added {
        let span = info_span!("open", path = %path.to_string_lossy());
        async {
            // Try to open the device.
            let (executor, status, identity) = match ctx.host().open_device(&path, ctx.runtime()).await {
                Ok(device) => {
                    let identity = (&*device.storage_device()).into_ui();
                    let executor = Some(DeviceExecutor::new(ctx.runtime(), path.clone(), device, ctx.update_tx()));
                    let status = ui::Status { outcome: ui::Outcome::Success, ..Default::default() };
                    (executor, status, Some(identity))
                }
                Err(err) => (None, ui::Status { message: err.to_shared_string(), outcome: ui::Outcome::Error }, None),
            };

            // Send out UI updates based on the opening result.
            let (path1, path2, path3, path4) = (path.clone(), path.clone(), path.clone(), path.clone());
            ctx.device_list().insert(path1, executor);
            ctx.update_device_list(move |ctx| add_device(ctx, path2)).await;
            ctx.update_device(&path, |ctx| set_status(ctx, status)).await;
            if let Some(identity) = identity {
                ctx.update_device(&path, |ctx| set_identity(ctx, identity)).await;
                ctx.update_device(&path, set_security_providers).await;
                ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path3, discover))).await;
                ctx.update_general(move |ctx| ctx.enqueue(Command::session(path4, get_features))).await;
            }
        }
        .instrument(span)
        .await;
    }
}

/// Close the device and remove it from the list.
#[instrument(skip(ctx))]
pub async fn close_device(mut ctx: DeviceListContext<'_>, path: PathBuf) {
    if let Some(maybe_exec) = ctx.device_list().remove(&path) {
        if let Some(exec) = maybe_exec {
            exec.close().await;
        }
        ctx.update_device_list(|ctx| remove_device(ctx, path)).await;
    }
}

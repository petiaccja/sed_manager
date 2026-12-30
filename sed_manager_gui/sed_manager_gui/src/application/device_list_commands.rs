//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashSet;
use std::path::PathBuf;

use sed_async::LocalRuntimeExt as _;
use sed_manager::Geometry;
use sed_manager_gui_slint as ui;
use sed_spec::methods::Properties;
use sed_tper::PropertiesChanged;
use slint::ToSharedString as _;
use tracing::{Instrument as _, info_span, instrument};

use crate::application::device_list_updates::{add_device, remove_device};
use crate::application::device_updates::{
    set_geometry, set_identity, set_protocol_properties, set_security_providers, set_stack_state, set_status,
};
use crate::application::general_updates::{set_scan_outcome, toast_error, toast_success, toast_warning};
use crate::application::setup_session_commands::get_feature_support;
use crate::application::tper_commands::{discover, get_stack_state};
use crate::command::{Command, DeviceExecutor, DeviceListContext, Update, UpdateTx};
use crate::ui_conv::IntoUi;

pub const SCAN_DEVICES_SUCCESS: &str = "Device list updated";
pub const SCAN_DEVICES_FAIL: &str = "Could not update device list";

/// Get a fresh list of storage devices on the host. Newly attached devices are
/// opened, detached devices are closed. Unless `silent`, a successful scan is
/// reported with a toast.
#[instrument(skip(ctx))]
pub async fn scan_devices(mut ctx: DeviceListContext<'_>, silent: bool) {
    ctx.update_general(move |ctx| set_scan_outcome(ctx, ui::Outcome::Pending)).await;

    // Get a fresh list of device paths.
    let mut paths: HashSet<_> = match ctx.host().list_devices().await {
        Ok(paths) => paths.into_iter().collect(),
        Err(err) => {
            ctx.update_general(move |ctx| set_scan_outcome(ctx, ui::Outcome::Error)).await;
            ctx.update_general(move |ctx| toast_error(ctx, SCAN_DEVICES_FAIL, err)).await;
            return;
        }
    };

    // Filter non-unicode devices.
    for non_unicode in paths.extract_if(|path| path != path.to_string_lossy().as_ref()) {
        let non_unicode = non_unicode.to_string_lossy().to_string();
        ctx.update_general(move |ctx| {
            toast_warning(
                ctx,
                "Device ignored",
                format!("Device paths must be valid unicode strings. The device {non_unicode} will be ignored"),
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
        open_device(&mut ctx, path).instrument(span).await;
    }

    ctx.update_general(move |ctx| set_scan_outcome(ctx, ui::Outcome::Success)).await;
    if !silent {
        ctx.update_general(|ctx| toast_success(ctx, SCAN_DEVICES_SUCCESS, "")).await;
    }
}

/// Close the device and remove it from the list.
#[instrument(skip(ctx))]
pub async fn close_device(mut ctx: DeviceListContext<'_>, path: PathBuf) {
    ctx.update_general(move |ctx| set_scan_outcome(ctx, ui::Outcome::Pending)).await;
    if let Some(maybe_exec) = ctx.device_list().remove(&path) {
        if let Some(exec) = maybe_exec {
            exec.close().await;
        }
        ctx.update_device_list(|ctx| remove_device(ctx, path)).await;
    }
    ctx.update_general(move |ctx| set_scan_outcome(ctx, ui::Outcome::Success)).await;
}

async fn open_device(ctx: &mut DeviceListContext<'_>, path: PathBuf) {
    // Try to open the device.
    let (executor, status, identity, spec, geometry, com_id, com_id_ext, capabilities, properties_changed) =
        match ctx.host().open_device(&path, ctx.runtime()).await {
            Ok(device) => {
                let identity: ui::Identity = (&*device.storage_device()).into_ui();
                // Without a known geometry, the sectors are displayed as LBAs and the capacity is unbounded.
                let geometry = device
                    .geometry()
                    .await
                    .unwrap_or(Geometry { logical_sector_size: 0, logical_sector_count: 1u64 << 62 });
                let spec = device.spec().ok().cloned();
                let com_id = device.com_id().ok();
                let com_id_ext = device.com_id_ext().ok();
                let capabilities = device.capabilities().ok();
                let properties_changed = device.properties_changed().ok();
                let executor = Some(DeviceExecutor::new(ctx.runtime(), path.clone(), device, ctx.update_tx()));
                let status = ui::Status { outcome: ui::Outcome::Success, ..Default::default() };
                (
                    executor,
                    status,
                    Some(identity),
                    spec,
                    Some(geometry),
                    com_id,
                    com_id_ext,
                    capabilities,
                    properties_changed,
                )
            }
            Err(err) => {
                let status = ui::Status { message: err.to_shared_string(), outcome: ui::Outcome::Error };
                (None, status, None, None, None, None, None, None, None)
            }
        };

    // Send out UI updates based on the opening result.
    let (path1, path2, path3, path4, path5) = (path.clone(), path.clone(), path.clone(), path.clone(), path.clone());
    ctx.device_list().insert(path1, executor);
    ctx.update_device_list(move |ctx| add_device(ctx, path2, spec)).await;
    ctx.update_device(&path, |ctx| set_status(ctx, status)).await;
    if let Some(identity) = identity {
        let security_supported = identity.security_commands;
        ctx.update_device(&path, move |ctx| set_identity(ctx, identity)).await;
        if let Some(geometry) = geometry {
            ctx.update_device(&path, move |ctx| set_geometry(ctx, geometry)).await;
        }
        // Devices without security support must not be sent any security commands.
        if security_supported {
            ctx.update_device(&path, set_security_providers).await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path3, discover))).await;
            ctx.update_general(move |ctx| {
                ctx.enqueue(Command::tper(path5, async |ctx| get_stack_state(ctx, true).await))
            })
            .await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::session(path4, get_feature_support))).await;
            ctx.update_device(&path, move |ctx| set_stack_state(ctx, com_id, com_id_ext, None)).await;
        }
        if let (Some(capabilities), Some(properties_changed)) = (capabilities, properties_changed) {
            ctx.runtime().spawn_local(listen_protocol_properties(
                path.clone(),
                ctx.update_tx(),
                properties_changed,
                capabilities,
            ));
        }
    }
}

async fn listen_protocol_properties(
    path: PathBuf,
    update_tx: UpdateTx,
    mut properties_changed: async_broadcast::Receiver<PropertiesChanged>,
    capabilities: Properties,
) {
    while let Ok(properties) = properties_changed.recv().await {
        let span = info_span!("properties_changed", path = %path.to_string_lossy());
        let capabilities = capabilities.clone();
        let update = Update::device(path.clone(), move |ctx| set_protocol_properties(ctx, capabilities, properties));
        let _: Result<_, _> = update_tx.send((span, update)).await;
    }
}

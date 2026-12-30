//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::path::PathBuf;

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;
use tracing::instrument;

use crate::command::DeviceListUpdateContext;

#[instrument(skip(ctx))]
pub fn add_device(mut ctx: DeviceListUpdateContext<'_>, path: PathBuf, spec: Option<DeviceSpec>) {
    let path_str = path.to_string_lossy().to_shared_string();
    let mut device = ui::Device::default();
    device.identity.path = path_str;
    ctx.device_list().insert(path.clone(), device);
    ctx.device_specs().insert(path, spec);
}

#[instrument(skip(ctx))]
pub fn remove_device(mut ctx: DeviceListUpdateContext<'_>, path: PathBuf) {
    ctx.device_list().remove(&path);
    ctx.device_specs().remove(&path);
}

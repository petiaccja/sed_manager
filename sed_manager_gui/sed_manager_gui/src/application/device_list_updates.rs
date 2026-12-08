use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;
use std::path::PathBuf;
use tracing::instrument;

use crate::associative_model::AssociativeModel;

#[instrument(skip(devices))]
pub fn add_device(devices: &mut AssociativeModel<PathBuf, ui::Device>, path: PathBuf) {
    let path_str = path.to_string_lossy().to_shared_string();
    let mut device = ui::Device::default();
    device.identity.path = path_str;
    devices.insert(path, device);
}

#[instrument(skip(devices))]
pub fn remove_device(devices: &mut AssociativeModel<PathBuf, ui::Device>, path: PathBuf) {
    devices.remove(&path);
}

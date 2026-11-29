use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;
use std::path::PathBuf;

use crate::{
    associative_model::AssociativeModel,
    command_::{Update, UpdateContext, UpdateDeviceList},
};

pub struct AddDevice(pub PathBuf);

impl UpdateDeviceList for AddDevice {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        let path_str = self.0.to_string_lossy().to_shared_string();
        let mut device = ui::Device::default();
        device.identity.path = path_str;
        devices.insert(self.0, device);
    }
}

impl Into<Update> for AddDevice {
    fn into(self) -> Update {
        Update::DeviceList(Box::new(self))
    }
}

pub struct RemoveDevice(pub PathBuf);

impl UpdateDeviceList for RemoveDevice {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        devices.remove(&self.0);
    }
}

impl Into<Update> for RemoveDevice {
    fn into(self) -> Update {
        Update::DeviceList(Box::new(self))
    }
}

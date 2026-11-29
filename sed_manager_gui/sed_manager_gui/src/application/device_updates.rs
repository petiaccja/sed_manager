use std::path::PathBuf;

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use sed_packet::discovery::Discovery;

use crate::{
    command_::{Update, UpdateContext, UpdateDevice},
    ui_conv::IntoUi as _,
};

//------------------------------------------------------------------------------
// Device status
//------------------------------------------------------------------------------

pub struct SetDeviceStatus(pub ui::Status);

impl UpdateDevice for SetDeviceStatus {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, device: &mut ui::Device, _device_spec: Option<&DeviceSpec>) {
        device.identity.status = self.0;
    }
}

//------------------------------------------------------------------------------
// Device identity
//------------------------------------------------------------------------------

pub struct SetDeviceIdentity(ui::Identity);

impl UpdateDevice for SetDeviceIdentity {
    fn apply(self: Box<Self>, _ctx: &mut UpdateContext, device: &mut ui::Device, _device_spec: Option<&DeviceSpec>) {
        device.identity = self.0;
    }
}

//------------------------------------------------------------------------------
// Discovery
//------------------------------------------------------------------------------

pub struct SetDiscovery(pub Discovery);

impl UpdateDevice for SetDiscovery {
    fn apply(self: Box<Self>, _: &mut UpdateContext, device: &mut ui::Device, _: Option<&DeviceSpec>) {
        (device.config, device.discovery) = (&self.0).into_ui();
    }
}

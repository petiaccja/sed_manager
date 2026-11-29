use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use sed_packet::discovery::Discovery;

use crate::{
    application::update::{UpdateContext, UpdateDevice},
    ui_conv::IntoUi as _,
};

//------------------------------------------------------------------------------
// Discovery
//------------------------------------------------------------------------------

pub struct UpdateDiscovery {
    pub discovery: Discovery,
}

impl UpdateDevice for UpdateDiscovery {
    fn apply(self: Box<Self>, _: &mut UpdateContext, device: &mut ui::Device, _: Option<&DeviceSpec>) {
        (device.config, device.discovery) = (&self.discovery).into_ui();
    }
}

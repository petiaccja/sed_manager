use sed_manager_gui_slint as ui;
use sed_packet::discovery::Discovery;
use tracing::instrument;

use crate::ui_conv::IntoUi as _;

//------------------------------------------------------------------------------
// Identitity and opening status
//------------------------------------------------------------------------------

#[instrument(skip(device))]
pub fn set_status(device: &mut ui::Device, status: ui::Status) {
    device.identity.status = status;
}

#[instrument(skip(device))]
pub fn set_identity(device: &mut ui::Device, identity: ui::Identity) {
    device.identity = identity;
}

//------------------------------------------------------------------------------
// Discovery
//------------------------------------------------------------------------------

#[instrument(skip(device))]
pub fn set_discovery(device: &mut ui::Device, discovery: Discovery) {
    (device.config, device.discovery) = (&discovery).into_ui();
}

#[instrument(skip(device))]
pub fn set_discovery_status(device: &mut ui::Device, status: ui::Status) {
    device.discovery.status = status;
}

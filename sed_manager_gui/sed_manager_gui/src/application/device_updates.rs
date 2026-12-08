//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager_gui_slint as ui;
use sed_packet::discovery::Discovery;
use tracing::instrument;

use crate::command_::DeviceUpdateContext;
use crate::ui_conv::IntoUi as _;

//------------------------------------------------------------------------------
// Identitity and opening status
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_status(mut ctx: DeviceUpdateContext<'_>, status: ui::Status) {
    ctx.device().identity.status = status;
}

#[instrument(skip(ctx))]
pub fn set_identity(mut ctx: DeviceUpdateContext<'_>, identity: ui::Identity) {
    ctx.device().identity = identity;
}

//------------------------------------------------------------------------------
// Discovery
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_discovery(mut ctx: DeviceUpdateContext<'_>, discovery: Discovery) {
    let device = ctx.device();
    (device.config, device.discovery) = (&discovery).into_ui();
}

#[instrument(skip(ctx))]
pub fn set_discovery_status(mut ctx: DeviceUpdateContext<'_>, status: ui::Status) {
    ctx.device().discovery.status = status;
}

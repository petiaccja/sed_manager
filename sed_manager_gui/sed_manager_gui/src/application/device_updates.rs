//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager_gui_slint as ui;
use sed_packet::discovery::Discovery;
use sed_spec::uid_registry::common;
use tracing::instrument;

use crate::command_::DeviceUpdateContext;
use crate::ui_conv::{IntoUi as _, IntoUiName as _};

//------------------------------------------------------------------------------
// Identitity and properties.
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_status(mut ctx: DeviceUpdateContext<'_>, status: ui::Status) {
    ctx.device().identity.status = status;
}

#[instrument(skip(ctx))]
pub fn set_identity(mut ctx: DeviceUpdateContext<'_>, identity: ui::Identity) {
    ctx.device().identity = identity;
}

pub fn set_features(mut ctx: DeviceUpdateContext<'_>, features: ui::DeviceFeatures) {
    ctx.device().features = features;
}

pub fn set_security_providers(mut ctx: DeviceUpdateContext<'_>) {
    if let Some(spec) = ctx.spec() {
        let features: Vec<_> = spec.feature_descriptors().collect();
        let admin_sp = common::admin::sp::ADMIN;
        let secondary_sp = spec.ssc().secondary_sp();

        let device = ctx.device();
        device.admin_sp.uid = (&admin_sp).into_ui();
        device.admin_sp.name = (&admin_sp).into_ui_name(&features, Some(admin_sp));
        if spec.locking_desc.is_some() {
            device.locking_sp.uid = (&secondary_sp).into_ui();
            device.locking_sp.name = (&secondary_sp).into_ui_name(&features, Some(admin_sp))
        }
    }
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

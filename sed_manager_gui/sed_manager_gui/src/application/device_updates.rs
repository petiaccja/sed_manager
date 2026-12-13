//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::rc::Rc;

use sed_manager_gui_slint as ui;
use sed_packet::com_id::{ComId, ComIdExt};
use sed_packet::com_id_request::ComIdState;
use sed_packet::discovery::Discovery;
use sed_spec::methods::Properties;
use sed_spec::uid_registry::common;
use sed_tper::PropertiesChanged;
use slint::{ToSharedString, VecModel};
use tracing::instrument;

use crate::command_::DeviceUpdateContext;
use crate::ui_conv::{CombinedProperties, IntoUi as _, IntoUiName as _};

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

#[instrument(skip(ctx))]
pub fn set_features(mut ctx: DeviceUpdateContext<'_>, features: ui::DeviceFeatures) {
    ctx.device().features = features;
}

#[instrument(skip(ctx))]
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

#[instrument(skip(ctx))]
pub fn set_stack_state(
    mut ctx: DeviceUpdateContext<'_>,
    com_id: Option<ComId>,
    com_id_ext: Option<ComIdExt>,
    state: Option<ComIdState>,
) {
    ctx.device().stack_status.com_id = ui::ComIdStatus {
        com_id: com_id.map(|com_id| com_id.0).unwrap_or_default().into(),
        com_id_ext: com_id_ext.map(|com_id_ext| com_id_ext.0).unwrap_or_default().into(),
        connected: com_id.is_some(),
        receptive: [Some(ComIdState::Issued), Some(ComIdState::Associated)].contains(&state),
        status: state.map(|status| status.to_shared_string()).unwrap_or("unavailable".to_shared_string()),
    };
}

#[instrument(skip(ctx))]
pub fn set_protocol_properties(
    mut ctx: DeviceUpdateContext<'_>,
    host_capabilities: Properties,
    properties: PropertiesChanged,
) {
    let combined = CombinedProperties {
        host: host_capabilities,
        device: Some(properties.remote_capabilities),
        outbound: Some(properties.properties.outbound),
        inbound: Some(properties.properties.inbound),
    };
    let model: VecModel<ui::ProtocolProperty> = (&combined).into_ui();
    ctx.device().stack_status.protocol = Rc::from(model).into();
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

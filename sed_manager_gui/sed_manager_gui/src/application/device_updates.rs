//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::rc::Rc;

use sed_manager::{Alignment, DeviceSpec, Geometry};
use sed_manager_gui_slint as ui;
use sed_packet::com_id::{ComId, ComIdExt};
use sed_packet::com_id_request::ComIdState;
use sed_packet::discovery::Discovery;
use sed_spec::methods::Properties;
use sed_spec::objects::{Authority, LockingRange, SecurityProviderRef};
use sed_spec::uid_registry::common;
use sed_tper::PropertiesChanged;
use slint::{Model, ModelExt as _, SharedString, ToSharedString, VecModel};
use tracing::instrument;

use crate::command::DeviceUpdateContext;
use crate::diff_model::{CommittedModel, DiffModel};
use crate::ui_conv::{CombinedProperties, IntoUi as _, IntoUiName as _, MbrDesc};

//------------------------------------------------------------------------------
// Identity and properties.
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_status(mut ctx: DeviceUpdateContext<'_>, status: ui::Status) {
    ctx.device().identity.status = status;
}

#[instrument(skip(ctx, identity))]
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
        // NOTE: The Slint model has no uniform representation of the secondary
        // SP yet, so whichever SP the SSC has (Locking, or Key Per I/O) is
        // stored in the `locking_sp` field.
        device.locking_sp.uid = (&secondary_sp).into_ui();
        device.locking_sp.name = (&secondary_sp).into_ui_name(&features, Some(admin_sp));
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
// UI session status.
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_secondary_session_active(mut ctx: DeviceUpdateContext<'_>, active: bool) {
    ctx.device().command_status.secondary_session_active = active;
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

//------------------------------------------------------------------------------
// Locking ranges
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_geometry(mut ctx: DeviceUpdateContext<'_>, geometry: Geometry) {
    ctx.device().geometry = (&geometry).into_ui();
}

#[instrument(skip(ctx))]
pub fn set_alignment(mut ctx: DeviceUpdateContext<'_>, alignment: Alignment) {
    ctx.device().alignment = (&alignment).into_ui();
}

#[instrument(skip(ctx))]
pub fn set_locking_ranges(mut ctx: DeviceUpdateContext<'_>, locking_ranges: Vec<LockingRange>) {
    let spec = ctx.spec();
    let features = spec.map(|spec| spec.feature_descriptors().collect::<Vec<_>>()).unwrap_or_default();
    let secondary_sp = spec.map(|spec| spec.ssc().secondary_sp());
    let locking_ranges: Vec<_> =
        locking_ranges.iter().map(|range| range.into_ui_name(&features, secondary_sp)).collect();
    ctx.device().locking_sp.locking_ranges = Rc::from(DiffModel::from(locking_ranges)).into();
}

//------------------------------------------------------------------------------
// Authorities
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_admin_authorities(mut ctx: DeviceUpdateContext<'_>, authorities: Vec<Authority>) {
    let admin_sp = Some(common::admin::sp::ADMIN);
    let (authorities, names, uids) = display_authorities(ctx.spec(), &authorities, admin_sp);
    let sp = &mut ctx.device().admin_sp;
    sp.authorities = authorities.into();
    sp.individual_authority_names = Rc::from(names).into();
    sp.individual_authority_uids = Rc::from(uids).into();
}

#[instrument(skip(ctx))]
pub fn set_secondary_sp_authorities(mut ctx: DeviceUpdateContext<'_>, authorities: Vec<Authority>) {
    let secondary_sp = ctx.spec().map(|spec| spec.ssc().secondary_sp());
    let (authorities, names, uids) = display_authorities(ctx.spec(), &authorities, secondary_sp);
    // NOTE: The Slint model has no uniform representation of the secondary SP
    // yet, so whichever SP the SSC has (Locking, or Key Per I/O) is stored in
    // the `locking_sp` field.
    let sp = &mut ctx.device().locking_sp;
    sp.authorities = authorities.into();
    sp.individual_authority_names = Rc::from(names).into();
    sp.individual_authority_uids = Rc::from(uids).into();
}

fn display_authorities(
    spec: Option<&DeviceSpec>,
    authorities: &[Authority],
    sp_ref: Option<SecurityProviderRef>,
) -> (
    Rc<DiffModel<ui::Authority>>,
    impl Model<Data = SharedString> + use<>,
    impl Model<Data = ui::Uid> + use<>,
) {
    // Convert the authority structures to their UI counterparts.
    let features = spec.map(|spec| spec.feature_descriptors().collect::<Vec<_>>()).unwrap_or_default();
    let authorities: Vec<ui::Authority> = authorities.iter().map(|auth| auth.into_ui_name(&features, sp_ref)).collect();
    let authorities = Rc::from(DiffModel::from(authorities));

    // Map and filter user names and UIDs for the login and password change
    // panels. These reflect the state on the device, so the uncommitted edits
    // are not visible. TODO: move this into Slint when feature is available.
    let individual_authorities = Rc::from(
        CommittedModel::new(authorities.clone()).filter(|authority| authority.has_password && authority.enabled),
    );
    let individual_authority_names = individual_authorities.clone().map(|auth| auth.name);
    let individual_authority_uids = individual_authorities.clone().map(|auth| auth.uid);
    (authorities, individual_authority_names, individual_authority_uids)
}

//------------------------------------------------------------------------------
// Shadow MBR
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_mbr(mut ctx: DeviceUpdateContext<'_>, mbr: MbrDesc) {
    ctx.device().locking_sp.mbr = (&mbr).into_ui();
}

/// Show how far the upload of the MBR image has got. `in_progress = false` makes the UI go back to idle.
#[instrument(skip(ctx))]
pub fn set_mbr_write_progress(mut ctx: DeviceUpdateContext<'_>, progress: f32, in_progress: bool) {
    let mbr = &mut ctx.device().locking_sp.mbr;
    mbr.writing_in_progress = in_progress;
    mbr.upload_progress = progress;
}

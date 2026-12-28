//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_manager_gui_slint as ui;
use sed_packet::MaxBytes;
use sed_packet::com_id_request::ComIdState;
use sed_spec::objects::{AuthorityRef, SecurityProviderRef};
use sed_spec::ssc::Ssc;
use sed_spec::uid_registry::common;
use sed_spec::uid_registry::core::shared::authority::SID;
use sed_spec::uid_registry::psid::admin::authority::PSID;
use slint::ToSharedString as _;
use tracing::instrument;

use crate::Error;
use crate::application::device_updates::{set_admin_authorities, set_feature_support, set_secondary_sp_authorities};
use crate::application::general_updates::{toast_error, toast_success};
use crate::application::tper_commands::discover;
use crate::command::{Command, SessionContext};
use crate::session::Session;
use crate::ui_conv::IntoUi as _;

pub const TAKE_OWNERSHIP_SUCCESS: &str = "Taken ownership";
pub const TAKE_OWNERSHIP_FAIL: &str = "Couldn't take ownership";
pub const ACTIVATE_SECONDARY_SP_SUCCESS: &str = "Device activated";
pub const ACTIVATE_SECONDARY_SP_FAIL: &str = "Couldn't activate device";
pub const CHANGE_PASSWORD_SUCCESS: &str = "Password changed";
pub const CHANGE_PASSWORD_FAIL: &str = "Could not change password";
pub const LIST_ADMIN_AUTHORITIES_SUCCESS: &str = "Admin authorities updated";
pub const LIST_ADMIN_AUTHORITIES_FAIL: &str = "Failed to list admin authorities";
pub const REVERT_DEVICE_SUCCESS: &str = "Reverted device successfully";
pub const REVERT_DEVICE_FAIL: &str = "Reverting device failed";

fn secondary_sp_name(ssc: Option<Ssc>) -> &'static str {
    match ssc {
        Some(Ssc::KeyPerIO) => "Key per I/O",
        Some(_) => "Locking",
        None => "Secondary SP",
    }
}

pub fn list_secondary_sp_authorities_success(ssc: Option<Ssc>) -> String {
    let sp_name = secondary_sp_name(ssc);
    format!("{sp_name} authorities updated")
}
pub fn list_secondary_sp_authorities_fail(ssc: Option<Ssc>) -> String {
    let sp_name = secondary_sp_name(ssc);
    format!("Failed to list {sp_name} authorities")
}

#[instrument(skip(ctx))]
pub async fn get_feature_support(mut ctx: SessionContext<'_, Session>) {
    use Ssc::*;

    // The setup session is deliberately not acquired through the context. Some
    // devices claim to support an SSC, but their static ComID is never issued
    // or associated, and they don't answer packetized traffic. Opening a
    // session on them would only wait for a timeout, and block the session
    // lane (and thus closing the device) in the meantime.
    let (device, session) = ctx.device_and_session();
    let com_id_state = device.query_com_id_state().await.unwrap_or(ComIdState::Inactive);
    let psid_supported = if matches!(com_id_state, ComIdState::Issued | ComIdState::Associated)
        && let Ok(session) = session
        && let Ok(session) = session.start_setup_session(device).await
    {
        session.is_psid_supported().await.unwrap_or(false)
    } else {
        false
    };

    let spec = device.spec().ok();
    let ssc = spec.map(|spec| spec.ssc());
    let locking_desc = spec.and_then(|spec| spec.locking_desc.as_ref());

    let secondary_sp_name = match ssc {
        Some(KeyPerIO) => "Key per I/O",
        Some(Enterprise | OpalV1 | OpalV2 | Opalite | PyriteV1 | PyriteV2 | Ruby) => "Locking",
        None => "None",
    };

    let feature_support = ui::FeatureSupport {
        activate_supported: ssc.map(Ssc::activate_supported).unwrap_or(false),
        kpio_supported: ssc == Some(KeyPerIO),
        locking_supported: locking_desc.is_some(),
        media_encryption_supported: locking_desc.map(|desc| desc.media_encryption).unwrap_or(false),
        psid_supported,
        revert_by_sid_supported: ssc.map(Ssc::revert_by_sid_supported).unwrap_or(false),
        secondary_sp_name: secondary_sp_name.to_shared_string(),
        ssc: ssc.into_ui(),
    };

    ctx.update_device(move |ctx| set_feature_support(ctx, feature_support)).await
}

#[instrument(skip(ctx, new_password))]
pub async fn take_ownership(mut ctx: SessionContext<'_, SetupSession>, new_password: MaxBytes<32>) {
    let result = async {
        let session = ctx.session()?;
        session.take_ownership(new_password).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => {
            let path = ctx.path().to_owned();
            ctx.update_general(move |ctx| toast_success(ctx, TAKE_OWNERSHIP_SUCCESS, "")).await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path, discover))).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, TAKE_OWNERSHIP_FAIL, err)).await,
    };
}

#[instrument(skip(ctx, sid_password))]
pub async fn activate_secondary_sp(mut ctx: SessionContext<'_, SetupSession>, sid_password: MaxBytes<32>) {
    let result = async {
        let session = ctx.session()?;
        session.activate_secondary_sp(sid_password).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => {
            let path = ctx.path().to_owned();
            ctx.update_general(move |ctx| toast_success(ctx, ACTIVATE_SECONDARY_SP_SUCCESS, "")).await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path, discover))).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, ACTIVATE_SECONDARY_SP_FAIL, err)).await,
    };
}

#[instrument(skip(ctx, password))]
pub async fn revert_device(
    mut ctx: SessionContext<'_, SetupSession>,
    scope: ui::RevertScope,
    authority: ui::RevertAuthority,
    password: MaxBytes<32>,
) {
    let result = async {
        let session = ctx.session()?;
        let authority = match authority {
            ui::RevertAuthority::Sid => SID,
            ui::RevertAuthority::Psid => PSID,
        };
        match scope {
            ui::RevertScope::Secondary => session.revert_secondary_sp(password).await,
            ui::RevertScope::Everything => session.revert_tper(authority, password).await,
        }
        .map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => {
            let path = ctx.path().to_owned();
            ctx.update_general(move |ctx| toast_success(ctx, REVERT_DEVICE_SUCCESS, "")).await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path, discover))).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, REVERT_DEVICE_FAIL, err)).await,
    };
}

#[instrument(skip(ctx, current_password, new_password))]
pub async fn change_password(
    mut ctx: SessionContext<'_, SetupSession>,
    sp: SecurityProviderRef,
    authority: AuthorityRef,
    current_password: MaxBytes<32>,
    new_password: MaxBytes<32>,
) {
    let result = async {
        let session = ctx.session()?;
        session.change_password(sp, authority, current_password, new_password).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => ctx.update_general(move |ctx| toast_success(ctx, CHANGE_PASSWORD_SUCCESS, "")).await,
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, CHANGE_PASSWORD_FAIL, err)).await,
    };
}

#[instrument(skip(ctx))]
pub async fn list_admin_authorities(mut ctx: SessionContext<'_, SetupSession>, silent: bool) {
    let result = async {
        let session = ctx.session()?;
        let sp_ref = common::admin::sp::ADMIN;
        session.list_authorities(sp_ref).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(authorities) => {
            if !silent {
                ctx.update_general(|ctx| toast_success(ctx, LIST_ADMIN_AUTHORITIES_SUCCESS, "")).await;
            }
            ctx.update_device(move |ctx| set_admin_authorities(ctx, authorities)).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, LIST_ADMIN_AUTHORITIES_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn list_secondary_sp_authorities(mut ctx: SessionContext<'_, SetupSession>, silent: bool) {
    let result: Result<_, Error> = async {
        let session = ctx.session()?;
        let sp_ref = session.spec().ssc().secondary_sp();
        let authorities = session.list_authorities(sp_ref).await.map_err(Error::from)?;
        Ok(authorities)
    }
    .await;
    let ssc = ctx.device().spec().map(|spec| spec.ssc()).ok();
    match result {
        Ok(authorities) => {
            if !silent {
                ctx.update_general(move |ctx| toast_success(ctx, list_secondary_sp_authorities_success(ssc), ""))
                    .await;
            }
            ctx.update_device(move |ctx| set_secondary_sp_authorities(ctx, authorities)).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, list_secondary_sp_authorities_fail(ssc), err)).await,
    }
}

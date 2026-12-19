//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::{Device, Error as SedError, LockingConfigSession, LockingRangePlanError};
use sed_packet::MaxBytes;
use sed_spec::objects::{AuthorityRef, LockingRange};
use tracing::instrument;

use crate::{
    Error,
    application::{
        device_updates::set_locking_ranges,
        general_updates::{toast_error, toast_success, toast_warning},
        tper_commands::reset_stack,
    },
    command_::{Command, SessionContext},
    session::Session,
};

pub const LOGIN_FAIL: &str = "Login failed";
pub const LOGOUT_FAIL: &str = "Logout failed";
pub const GET_LOCKING_RANGES_SUCCESS: &str = "Locking ranges updated";
pub const GET_LOCKING_RANGES_FAIL: &str = "Failed to update locking ranges";
pub const COMMIT_LOCKING_RANGES_SUCCESS: &str = "Locking ranges written to device";
pub const COMMIT_LOCKING_RANGES_FAIL: &str = "Could not write locking ranges";

#[instrument(skip(ctx, password))]
pub async fn login(mut ctx: SessionContext<'_, Session>, authority: AuthorityRef, password: MaxBytes<32>) {
    async fn login(
        device: &Device,
        maybe_session: Result<&mut Session, Error>,
        authority: AuthorityRef,
        password: MaxBytes<32>,
    ) -> Result<(), Error> {
        maybe_session?.start_locking_config_session(device, authority, Some(password)).await?;
        Ok(())
    }

    let (device, maybe_session) = ctx.device_and_session();
    match login(device, maybe_session, authority, password).await {
        Ok(_) => {
            let ranges_cmd = Command::session(ctx.path(), async |ctx| get_locking_ranges(ctx, true).await);
            ctx.update_general(|ctx| ctx.enqueue(ranges_cmd)).await;
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, LOGIN_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn get_locking_ranges(mut ctx: SessionContext<'_, LockingConfigSession>, silent: bool) {
    let result = async { ctx.session()?.get_locking_ranges().await.map_err(Error::from) }.await;
    match result {
        Ok(locking_ranges) => {
            ctx.update_device(|ctx| set_locking_ranges(ctx, locking_ranges)).await;
            if !silent {
                ctx.update_general(|ctx| toast_success(ctx, GET_LOCKING_RANGES_SUCCESS, "")).await;
            }
        }
        Err(err) => {
            ctx.update_device(|ctx| set_locking_ranges(ctx, vec![])).await;
            ctx.update_general(|ctx| toast_error(ctx, GET_LOCKING_RANGES_FAIL, err)).await;
        }
    }
}

#[instrument(skip(ctx))]
pub async fn commit_locking_ranges(
    mut ctx: SessionContext<'_, LockingConfigSession>,
    committed: Option<Vec<LockingRange>>,
    desired: Vec<LockingRange>,
) {
    let result = async {
        let (device, session) = ctx.device_and_session();
        let geometry = device.geometry().await?;
        session?.set_locking_ranges(committed.as_deref(), &desired, geometry.logical_sector_count).await?;
        Ok::<(), Error>(())
    }
    .await;
    match result {
        Ok(_) => {
            let command = Command::session(ctx.path(), async |ctx| get_locking_ranges(ctx, true).await);
            ctx.update_general(|ctx| ctx.enqueue(command)).await;
            ctx.update_general(|ctx| toast_success(ctx, COMMIT_LOCKING_RANGES_SUCCESS, "")).await;
        }
        Err(err) => {
            let refresh_locking_ranges = match &err {
                Error::Sed(SedError::LockingRangeUpdateRejected(plan_err)) => match plan_err {
                    LockingRangePlanError::CurrentNotMatchingExpected { .. } => true, // Ranges are already stale.
                    LockingRangePlanError::NotOnDevice { .. } => true,                // We have invalid range UIDs.
                    _ => false, // The user entered something incorrect -> keep their changes so they can refine.
                },
                _ => true, // We no longer know the exact state of the ranges.
            };
            if refresh_locking_ranges {
                let command = Command::session(ctx.path(), async |ctx| get_locking_ranges(ctx, true).await);
                ctx.update_general(|ctx| ctx.enqueue(command)).await;
            }
            ctx.update_general(|ctx| toast_error(ctx, COMMIT_LOCKING_RANGES_FAIL, err)).await;
        }
    }
}

#[instrument(skip(ctx))]
pub async fn logout(mut ctx: SessionContext<'_, Session>) {
    if let Ok(session) = ctx.session()
        && matches!(session, Session::LockingConfig(_))
        && let Err(error) = session.close().await
    {
        let path = ctx.path().to_owned();
        ctx.update_general(move |ctx| {
            toast_warning(
                ctx,
                LOGOUT_FAIL,
                format!("Recovering with a stack reset because the device isn't responding properly: {error}"),
            )
        })
        .await;
        ctx.update_general(|ctx| ctx.enqueue(Command::tper(path, reset_stack))).await;
    }
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::path::PathBuf;

use futures::AsyncReadExt as _;
use sed_manager::{Device, Error as SedError, LockingConfigSession, LockingRangePlanError};
use sed_packet::MaxBytes;
use sed_spec::objects::{Authority, AuthorityRef, LockingRange, LockingRangeRef, MbrControl};
use tracing::instrument;

use crate::Error;
use crate::application::cancellation::CancelToken;
use crate::application::device_updates::{
    set_access_control, set_alignment, set_locking_ranges, set_mbr, set_mbr_write_progress,
    set_secondary_sp_authorities,
};
use crate::application::general_updates::{toast_error, toast_info, toast_success, toast_warning};
use crate::application::tper_commands::reset_stack;
use crate::command::{Command, SessionContext};
use crate::error::FileError;
use crate::session::Session;
use crate::ui_conv::MbrDesc;

pub const LOGIN_FAIL: &str = "Login failed";
pub const LOGOUT_FAIL: &str = "Logout failed";
pub const GET_ALIGNMENT_FAIL: &str = "Could not get alignment";
pub const ERASE_LOCKING_RANGE_SUCCESS: &str = "Locking range erased";
pub const ERASE_LOCKING_RANGE_FAIL: &str = "Failed to erase locking range";
pub const GET_AUTHORITIES_SUCCESS: &str = "Locking authorities updated";
pub const GET_AUTHORITIES_FAIL: &str = "Failed to list locking authorities";
pub const COMMIT_AUTHORITIES_SUCCESS: &str = "Authorities written to device";
pub const COMMIT_AUTHORITIES_FAIL: &str = "Could not write authorities";
pub const CHANGE_LOCKING_PASSWORD_SUCCESS: &str = "Password changed";
pub const CHANGE_LOCKING_PASSWORD_FAIL: &str = "Could not change password";
pub const GET_MBR_SUCCESS: &str = "Shadow MBR status updated";
pub const GET_MBR_FAIL: &str = "Failed to update shadow MBR status";
pub const COMMIT_MBR_CONTROL_SUCCESS: &str = "MBR control updated";
pub const COMMIT_MBR_CONTROL_FAIL: &str = "Could not update MBR control";
pub const WRITE_MBR_SUCCESS: &str = "MBR image written";
pub const WRITE_MBR_CANCELLED: &str = "Cancelled writing MBR image";
pub const WRITE_MBR_FAIL: &str = "Failed to write MBR image";
pub const GET_LOCKING_RANGES_SUCCESS: &str = "Locking ranges updated";
pub const GET_LOCKING_RANGES_FAIL: &str = "Failed to update locking ranges";
pub const COMMIT_LOCKING_RANGES_SUCCESS: &str = "Locking ranges written to device";
pub const COMMIT_LOCKING_RANGES_FAIL: &str = "Could not write locking ranges";
pub const GET_ACCESS_CONTROL_SUCCESS: &str = "Access control updated";
pub const GET_ACCESS_CONTROL_FAIL: &str = "Failed to update access control";
pub const COMMIT_ACCESS_CONTROL_SUCCESS: &str = "Access control written to device";
pub const COMMIT_ACCESS_CONTROL_FAIL: &str = "Could not write access control";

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
            // The alignment goes first, because the locking range editor needs it as soon as the ranges show up.
            let alignment_cmd = Command::session(ctx.path(), async |ctx| get_alignment(ctx).await);
            let authorities_cmd = Command::session(ctx.path(), async |ctx| get_authorities(ctx, true).await);
            let ranges_cmd = Command::session(ctx.path(), async |ctx| get_locking_ranges(ctx, true).await);
            let access_control_cmd = Command::session(ctx.path(), async |ctx| get_access_control(ctx, true).await);
            let mbr_cmd = Command::session(ctx.path(), async |ctx| get_mbr(ctx, true).await);
            ctx.update_general(|ctx| {
                ctx.enqueue(alignment_cmd);
                ctx.enqueue(authorities_cmd);
                ctx.enqueue(ranges_cmd);
                ctx.enqueue(access_control_cmd);
                ctx.enqueue(mbr_cmd);
            })
            .await;
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, LOGIN_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn get_alignment(mut ctx: SessionContext<'_, LockingConfigSession>) {
    let result = async { ctx.session()?.get_alignment().await.map_err(Error::from) }.await;
    match result {
        Ok(alignment) => ctx.update_device(|ctx| set_alignment(ctx, alignment)).await,
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, GET_ALIGNMENT_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn erase_locking_range(mut ctx: SessionContext<'_, LockingConfigSession>, locking_range: LockingRangeRef) {
    let result = async { ctx.session()?.erase_locking_range(locking_range).await.map_err(Error::from) }.await;
    match result {
        Ok(_) => ctx.update_general(|ctx| toast_success(ctx, ERASE_LOCKING_RANGE_SUCCESS, "")).await,
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, ERASE_LOCKING_RANGE_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn get_authorities(mut ctx: SessionContext<'_, LockingConfigSession>, silent: bool) {
    let result = async { ctx.session()?.get_authorities().await.map_err(Error::from) }.await;
    match result {
        Ok(authorities) => {
            ctx.update_device(|ctx| set_secondary_sp_authorities(ctx, authorities)).await;
            if !silent {
                ctx.update_general(|ctx| toast_success(ctx, GET_AUTHORITIES_SUCCESS, "")).await;
            }
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, GET_AUTHORITIES_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn commit_authorities(
    mut ctx: SessionContext<'_, LockingConfigSession>,
    committed: Option<Vec<Authority>>,
    desired: Vec<Authority>,
) {
    let result =
        async { ctx.session()?.set_authorities(committed.as_deref(), &desired).await.map_err(Error::from) }.await;
    let refresh = Command::session(ctx.path(), async |ctx| get_authorities(ctx, true).await);
    match result {
        Ok(_) => {
            ctx.update_general(|ctx| ctx.enqueue(refresh)).await;
            ctx.update_general(|ctx| toast_success(ctx, COMMIT_AUTHORITIES_SUCCESS, "")).await;
        }
        Err(err) => {
            // Unlike the locking ranges, every rejection of the authorities means that the UI is out of sync with the
            // device, so there is no case in which the user's changes should be kept.
            ctx.update_general(|ctx| ctx.enqueue(refresh)).await;
            ctx.update_general(|ctx| toast_error(ctx, COMMIT_AUTHORITIES_FAIL, err)).await;
        }
    }
}

#[instrument(skip(ctx, new_password))]
pub async fn change_locking_password(
    mut ctx: SessionContext<'_, LockingConfigSession>,
    authority: AuthorityRef,
    new_password: MaxBytes<32>,
) {
    let result = async { ctx.session()?.change_password(authority, new_password).await.map_err(Error::from) }.await;
    match result {
        Ok(_) => ctx.update_general(|ctx| toast_success(ctx, CHANGE_LOCKING_PASSWORD_SUCCESS, "")).await,
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, CHANGE_LOCKING_PASSWORD_FAIL, err)).await,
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
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, GET_LOCKING_RANGES_FAIL, err)).await,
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
pub async fn get_access_control(mut ctx: SessionContext<'_, LockingConfigSession>, silent: bool) {
    let result = async { ctx.session()?.get_access_control().await.map_err(Error::from) }.await;
    match result {
        Ok(access_control) => {
            ctx.update_device(|ctx| set_access_control(ctx, access_control)).await;
            if !silent {
                ctx.update_general(|ctx| toast_success(ctx, GET_ACCESS_CONTROL_SUCCESS, "")).await;
            }
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, GET_ACCESS_CONTROL_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn get_mbr(mut ctx: SessionContext<'_, LockingConfigSession>, silent: bool) {
    let result = async {
        let (device, session) = ctx.device_and_session();
        let session = session?;
        let geometry = device.geometry().await?;
        let size = match session.get_mbr_size().await {
            Ok(size) => size,
            // Not a failure: the shadow MBR is an optional feature.
            Err(SedError::NotSupported) => return Ok(MbrDesc { supported: false, size: None, control: None }),
            Err(err) => return Err(err.into()),
        };
        let control = session.get_mbr_control().await?;
        Ok::<_, Error>(MbrDesc {
            supported: true,
            size: Some(size / geometry.logical_sector_size),
            control: Some(control),
        })
    }
    .await;
    match result {
        Ok(mbr) => {
            ctx.update_device(|ctx| set_mbr(ctx, mbr)).await;
            if !silent {
                ctx.update_general(|ctx| toast_success(ctx, GET_MBR_SUCCESS, "")).await;
            }
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, GET_MBR_FAIL, err)).await,
    }
}

#[instrument(skip(ctx))]
pub async fn commit_mbr_control(mut ctx: SessionContext<'_, LockingConfigSession>, mbr_control: MbrControl) {
    let result = async { ctx.session()?.set_mbr_control(mbr_control).await.map_err(Error::from) }.await;
    // The state is re-read even after a failure, because the UI switches have already been flipped.
    let refresh = Command::session(ctx.path(), async |ctx| get_mbr(ctx, true).await);
    ctx.update_general(|ctx| ctx.enqueue(refresh)).await;
    match result {
        Ok(_) => ctx.update_general(|ctx| toast_success(ctx, COMMIT_MBR_CONTROL_SUCCESS, "")).await,
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, COMMIT_MBR_CONTROL_FAIL, err)).await,
    }
}

/// Size of the pieces in which the image is sent to the device.
const MBR_CHUNK_SIZE: usize = 1048576;

enum WriteOutcome {
    Completed,
    Cancelled,
}

#[instrument(skip(ctx, image_path, token), fields(file_len))]
pub async fn write_mbr(mut ctx: SessionContext<'_, LockingConfigSession>, image_path: PathBuf, token: CancelToken) {
    const WRITE_MBR_PARTIAL: &str = "The sectors written before the cancellation remain on the shadow MBR.";

    async fn write(
        ctx: &mut SessionContext<'_, LockingConfigSession>,
        image_path: PathBuf,
        mut token: CancelToken,
    ) -> Result<WriteOutcome, Error> {
        let io_err = |cause: std::io::Error| FileError::Io { cause: cause.into() };
        let mut file = async_fs::File::open(&image_path).await.map_err(io_err)?;
        let file_len = file.metadata().await.map_err(io_err)?.len();
        let mbr_len = ctx.session()?.get_mbr_size().await? as u64;
        tracing::Span::current().record("file_len", file_len);
        if file_len > mbr_len {
            return Err(FileError::FileTooBig { maximum_size: mbr_len, actual_size: file_len }.into());
        }

        let mut buffer = vec![0; MBR_CHUNK_SIZE];
        let mut offset = 0;
        ctx.update_device(|ctx| set_mbr_write_progress(ctx, 0.0, true)).await;
        loop {
            if token.cancelled() {
                return Ok(WriteOutcome::Cancelled);
            }
            let bytes_read = match file.read(&mut buffer).await {
                Ok(0) => break,
                Ok(bytes_read) => bytes_read,
                Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(cause) => return Err(io_err(cause).into()),
            };
            ctx.session()?.write_mbr(offset, &buffer[..bytes_read]).await?;
            offset += bytes_read as u64;
            let progress = offset as f32 / file_len.max(1).max(offset) as f32;
            ctx.update_device(move |ctx| set_mbr_write_progress(ctx, progress, true)).await;
        }
        Ok(WriteOutcome::Completed)
    }

    let result = write(&mut ctx, image_path, token).await;
    ctx.update_device(|ctx| set_mbr_write_progress(ctx, 0.0, false)).await;
    match result {
        Ok(WriteOutcome::Completed) => ctx.update_general(|ctx| toast_success(ctx, WRITE_MBR_SUCCESS, "")).await,
        Ok(WriteOutcome::Cancelled) => {
            ctx.update_general(|ctx| toast_info(ctx, WRITE_MBR_CANCELLED, WRITE_MBR_PARTIAL)).await
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, WRITE_MBR_FAIL, err)).await,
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

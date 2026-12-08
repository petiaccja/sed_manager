//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_packet::MaxBytes;
use slint::ToSharedString as _;
use tracing::instrument;

use sed_manager_gui_slint as ui;

use crate::Error;
use crate::application::device_updates::{set_discovery, set_discovery_status};
use crate::application::general_updates::{toast_error, toast_success};
use crate::command_::{Command, SessionContext, TperContext};
use crate::error::InputError;

//------------------------------------------------------------------------------
// Discover
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub async fn discover(ctx: TperContext<'_>) {
    let result = ctx.device().discover().await;
    match result {
        Ok(discovery) => ctx.update_device(move |ctx| set_discovery(ctx, discovery)).await,
        Err(err) => {
            let status = ui::Status { message: err.to_shared_string(), outcome: ui::Outcome::Error };
            ctx.update_device(move |ctx| set_discovery_status(ctx, status)).await
        }
    }
}

//------------------------------------------------------------------------------
// Take ownership
//------------------------------------------------------------------------------

#[instrument(skip(ctx, new_password))]
pub async fn take_ownership(mut ctx: SessionContext<'_, SetupSession>, new_password: MaxBytes<32>) {
    let result = async {
        let session = ctx.session()?;
        session.take_owneship(new_password).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => {
            let path = ctx.path().to_owned();
            ctx.update_general(move |ctx| toast_success(ctx, "Taken ownership", "")).await;
            ctx.update_general(move |ctx| ctx.enqueue(Command::tper(path, discover))).await;
        }
        Err(err) => ctx.update_general(move |ctx| toast_error(ctx, "Couldn't take ownership", err)).await,
    };
}

//------------------------------------------------------------------------------
// Utility
//------------------------------------------------------------------------------

pub fn convert_password(password: &str) -> Result<MaxBytes<32>, Error> {
    let bytes = password.as_bytes();
    bytes
        .try_into()
        .map_err(|_| InputError::PasswordTooLong { limit: 32, provided: bytes.len() }.into())
}

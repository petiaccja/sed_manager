//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_packet::MaxBytes;
use tracing::instrument;

use crate::Error;
use crate::application::device_updates::SetDiscovery;
use crate::application::general_updates::{NextCommand, Toast};
use crate::command_::{Command, IntoDeviceUpdate, SessionContext, TperContext};
use crate::error::InputError;

//------------------------------------------------------------------------------
// Discover
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub async fn discover(ctx: TperContext<'_>) {
    let result = ctx.device().discover().await;
    match result {
        Ok(discovery) => ctx.update(SetDiscovery(discovery).into_update(ctx.path())).await,
        Err(err) => ctx.update(Toast::error("L0 discovery failed", err).into()).await,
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
            ctx.update(Toast::success("Taken ownership", "").into()).await;
            ctx.update(NextCommand(Command::tper(ctx.path(), discover)).into()).await;
        }
        Err(err) => ctx.update(Toast::error("Couldn't take ownership", err).into()).await,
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

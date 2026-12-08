//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_packet::MaxBytes;
use tracing::instrument;

use crate::Error;
use crate::application::general_updates::{toast_error, toast_success};
use crate::application::tper_commands::discover;
use crate::command_::{Command, SessionContext};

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

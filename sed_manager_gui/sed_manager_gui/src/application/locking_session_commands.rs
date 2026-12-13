//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::Device;
use sed_packet::MaxBytes;
use sed_spec::objects::AuthorityRef;
use tracing::instrument;

use crate::{
    Error,
    application::{
        general_updates::{toast_error, toast_warning},
        tper_commands::reset_stack,
    },
    command_::{Command, SessionContext},
    session::Session,
};

pub const LOGIN_FAIL: &str = "Login failed";
pub const LOGOUT_FAIL: &str = "Logout failed";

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
        Ok(_) => (),
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, LOGIN_FAIL, err)).await,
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

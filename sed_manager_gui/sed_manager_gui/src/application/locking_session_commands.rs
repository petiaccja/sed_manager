//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::Device;
use sed_packet::MaxBytes;
use sed_spec::objects::AuthorityRef;

use crate::{
    Error,
    application::{general_updates::toast_error, tper_commands::reset_stack},
    command_::{Command, SessionContext},
    session::Session,
};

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
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, "Login failed", err)).await,
    }
}

pub async fn logout(mut ctx: SessionContext<'_, Session>) {
    if let Ok(session) = ctx.session()
        && matches!(session, Session::LockingConfig(_))
    {
        if let Err(_) = session.close().await {
            let path = ctx.path().to_owned();
            ctx.update_general(|ctx| ctx.enqueue(Command::tper(path, reset_stack))).await
        }
    }
}

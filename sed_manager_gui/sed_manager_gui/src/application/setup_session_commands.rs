//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_packet::MaxBytes;
use slint::SharedString;

use crate::Error;
use crate::application::device_updates::SetDiscovery;
use crate::application::general_updates::{NextCommand, Toast};
use crate::command_::{Command, IntoDeviceUpdate, SessionCommand, SessionContext, TperCommand, TperContext, Update};
use crate::error::InputError;

//------------------------------------------------------------------------------
// Discover
//------------------------------------------------------------------------------

pub struct Discover;

impl TperCommand for Discover {
    async fn run(self, ctx: TperContext<'_>) {
        let result = ctx.device().discover().await;
        match result {
            Ok(discovery) => ctx.update(SetDiscovery(discovery).into_update(ctx.path())).await,
            Err(err) => ctx.update(Toast::error("L0 discovery failed", err).into()).await,
        }
    }
}

//------------------------------------------------------------------------------
// Take ownership
//------------------------------------------------------------------------------

pub struct TakeOwnership {
    new_password: MaxBytes<32>,
}

impl TakeOwnership {
    pub fn new(new_password: SharedString) -> Result<Self, Update> {
        match convert_password(&new_password) {
            Ok(new_password) => Ok(Self { new_password }),
            Err(err) => Err(Toast::error("Couldn't take ownership", err).into()),
        }
    }
}

impl SessionCommand for TakeOwnership {
    type Session = SetupSession;

    async fn run(self, mut ctx: SessionContext<'_, SetupSession>) {
        let result = async {
            let session = ctx.session()?;
            session.take_owneship(self.new_password).await.map_err(Error::from)
        }
        .await;
        match result {
            Ok(_) => {
                ctx.update(Toast::success("Taken ownership", "").into()).await;
                ctx.update(NextCommand(Command::Tper(ctx.path().to_owned(), Box::new(Discover))).into()).await;
            }
            Err(err) => ctx.update(Toast::error("Couldn't take ownership", err).into()).await,
        };
    }
}

pub async fn take_ownership(mut ctx: SessionContext<'_, SetupSession>, new_password: MaxBytes<32>) {
    let result = async {
        let session = ctx.session()?;
        session.take_owneship(new_password).await.map_err(Error::from)
    }
    .await;
    match result {
        Ok(_) => {
            ctx.update(Toast::success("Taken ownership", "").into()).await;
            ctx.update(NextCommand(Command::Tper(ctx.path().to_owned(), Box::new(Discover))).into()).await;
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

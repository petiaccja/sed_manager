//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::SetupSession;
use sed_packet::MaxBytes;
use slint::SharedString;

use crate::Error;
use crate::application::command::{Command, SessionCommand, SessionContext, TperCommand};
use crate::application::device_updates::UpdateDiscovery;
use crate::application::update::{NextCommand, Toast, Update};
use crate::error::InputError;

use super::command::TperContext;

//------------------------------------------------------------------------------
// Discover
//------------------------------------------------------------------------------

pub struct Discover;

impl TperCommand for Discover {
    async fn run(self, ctx: &TperContext<'_>) -> Vec<Update> {
        let result = ctx.device().discover().await;
        match result {
            Ok(discovery) => vec![Update::device(ctx.path(), UpdateDiscovery { discovery })],
            Err(err) => vec![Toast::error("L0 discovery failed", err).into()].into(),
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

    async fn run(self, ctx: &mut SessionContext<'_, SetupSession>) -> Vec<Update> {
        let result = async {
            let session = ctx.session()?;
            session.take_owneship(self.new_password).await.map_err(Error::from)
        }
        .await;
        match result {
            Ok(_) => vec![
                Toast::success("Taken ownership", "").into(),
                NextCommand { command: Command::Tper(ctx.path().to_owned(), Box::new(Discover)) }.into(),
            ],
            Err(err) => vec![Toast::error("Couldn't take ownership", err).into()],
        }
    }
}

//------------------------------------------------------------------------------
// Utility
//------------------------------------------------------------------------------

fn convert_password(password: &str) -> Result<MaxBytes<32>, Error> {
    let bytes = password.as_bytes();
    bytes
        .try_into()
        .map_err(|_| InputError::PasswordTooLong { limit: 32, provided: bytes.len() }.into())
}

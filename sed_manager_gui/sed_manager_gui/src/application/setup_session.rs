//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::{DeviceSpec, SetupSession};
use sed_manager_gui_slint as ui;
use sed_packet::MaxBytes;
use slint::SharedString;

use crate::Error;
use crate::application::command::{SessionCommand, SessionContext};
use crate::application::update::{UpdateContext, UpdateDevice};
use crate::error::InputError;

pub struct TakeOwnership {
    new_password: MaxBytes<32>,
}

impl TakeOwnership {
    pub fn new(new_password: SharedString) -> Result<Self, TakeOwnershipResult> {
        let new_password = convert_password(&new_password).map_err(|err| TakeOwnershipResult { result: Err(err) })?;
        Ok(Self { new_password })
    }
}

impl SessionCommand for TakeOwnership {
    type Session = SetupSession;

    async fn run(self, ctx: &mut SessionContext<'_, SetupSession>) -> Box<dyn UpdateDevice + Send> {
        let result = async move {
            let session = ctx.session()?;
            session.take_owneship(self.new_password).await.map_err(Into::into)
        }
        .await;
        Box::new(TakeOwnershipResult { result })
    }
}

pub struct TakeOwnershipResult {
    result: Result<(), Error>,
}

impl UpdateDevice for TakeOwnershipResult {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, _device: &mut ui::Device, _device_spec: Option<&DeviceSpec>) {
        match self.result {
            Ok(_) => ctx.success("Taken ownership", ""),
            Err(err) => ctx.error("Couldn't take ownership", err),
        }
    }
}

fn convert_password(password: &str) -> Result<MaxBytes<32>, Error> {
    let bytes = password.as_bytes();
    bytes
        .try_into()
        .map_err(|_| InputError::PasswordTooLong { limit: 32, provided: bytes.len() }.into())
}

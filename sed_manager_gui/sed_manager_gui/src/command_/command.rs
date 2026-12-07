//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use futures::future::LocalBoxFuture;
use sed_async::LocalRuntime;
use sed_manager::{Device, Host, LockingConfigSession, SetupSession};

use crate::Error;
use crate::command_::command_executor::DeviceExecutor;
use crate::command_::update::{Update, UpdateTx};
use crate::session::Session;

//------------------------------------------------------------------------------
// Command classes
//------------------------------------------------------------------------------

// A command is an async function or closure that receives a context by value.
// The command is created on the UI thread and executed on the command thread,
// so the closure must be `Send`. The future it returns is only ever polled on
// the command thread, so it does not need to be `Send`, and it may borrow from
// the context.

/// A command that changes the set of open devices.
pub type DeviceListCommand = Box<dyn for<'a> FnOnce(DeviceListContext<'a>) -> LocalBoxFuture<'a, ()> + Send>;

/// A command that works on the SD or the TPer, without a tokenized session.
pub type TperCommand = Box<dyn for<'a> FnOnce(TperContext<'a>) -> LocalBoxFuture<'a, ()> + Send>;

/// A command that needs to open or use tokenized sessions.
pub type SessionCommand = Box<dyn for<'a> FnOnce(SessionContext<'a, Session>) -> LocalBoxFuture<'a, ()> + Send>;

//------------------------------------------------------------------------------
// Device list context
//------------------------------------------------------------------------------

pub struct DeviceListContext<'a> {
    runtime: &'a dyn LocalRuntime,
    host: &'a Host,
    /// All known devices. `None` means the device is known, but opening it failed.
    devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
    update_tx: &'a UpdateTx,
}

impl<'a> DeviceListContext<'a> {
    pub fn new(
        runtime: &'a dyn LocalRuntime,
        host: &'a Host,
        devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
        update_tx: &'a UpdateTx,
    ) -> Self {
        Self { runtime, host, devices_list, update_tx }
    }

    pub fn host(&self) -> &'a Host {
        self.host
    }

    pub fn runtime(&self) -> &'a dyn LocalRuntime {
        self.runtime
    }

    pub fn update_tx(&self) -> UpdateTx {
        self.update_tx.clone()
    }

    pub fn device_list<'b>(&'b mut self) -> &'b mut HashMap<PathBuf, Option<DeviceExecutor>> {
        self.devices_list
    }

    pub async fn update(&self, update: impl Into<Update>) {
        let _: Result<_, _> = self.update_tx.send(update.into()).await;
    }
}

//------------------------------------------------------------------------------
// TPer context
//------------------------------------------------------------------------------

pub struct TperContext<'a> {
    path: &'a Path,
    device: &'a Device,
    update_tx: &'a UpdateTx,
}

impl<'a> TperContext<'a> {
    pub fn new(path: &'a Path, device: &'a Device, update_tx: &'a UpdateTx) -> Self {
        Self { path, device, update_tx }
    }

    pub fn path(&self) -> &'a Path {
        self.path
    }

    pub fn device(&self) -> &'a Device {
        self.device
    }

    /// Send an update to the UI. Use this for updated while the the command is
    /// in flight, like command progress.
    pub async fn update(&self, update: Update) {
        let _: Result<_, _> = self.update_tx.send(update).await;
    }
}

//------------------------------------------------------------------------------
// Session context
//------------------------------------------------------------------------------

pub struct SessionContext<'a, S> {
    path: &'a Path,
    device: &'a Device,
    session: Result<&'a mut S, Error>,
    update_tx: &'a UpdateTx,
}

impl<'a, S> SessionContext<'a, S> {
    pub fn new(path: &'a Path, device: &'a Device, session: Result<&'a mut S, Error>, update_tx: &'a UpdateTx) -> Self {
        Self { path, device, session, update_tx }
    }

    pub fn path(&self) -> &'a Path {
        self.path
    }

    pub fn device(&self) -> &'a Device {
        self.device
    }

    pub fn session(&mut self) -> Result<&mut S, Error> {
        self.session.as_deref_mut().map_err(|err| err.clone())
    }

    /// Send an update to the UI. Use this for updated while the the command is
    /// in flight, like command progress.
    pub async fn update(&self, update: Update) {
        let _: Result<_, _> = self.update_tx.send(update).await;
    }
}

impl<'a> SessionContext<'a, Session> {
    pub async fn acquire<S: AcquireSession>(self) -> SessionContext<'a, S> {
        let Self { path, device, session, update_tx } = self;
        let session = match session {
            Ok(session) => S::acquire(device, session).await,
            Err(err) => Err(err),
        };
        SessionContext { path, device, session, update_tx }
    }
}

//------------------------------------------------------------------------------
// Session acquisition
//------------------------------------------------------------------------------

/// Derives from the [`Session`] whatever specific type of session a
/// [`SessionCommand`] needs.
pub trait AcquireSession: Sized + 'static {
    fn acquire<'a>(
        device: &'a Device,
        session: &'a mut Session,
    ) -> impl Future<Output = Result<&'a mut Self, Error>> + 'a;
}

impl AcquireSession for Session {
    async fn acquire<'a>(_device: &'a Device, session: &'a mut Session) -> Result<&'a mut Self, Error> {
        Ok(session)
    }
}

impl AcquireSession for SetupSession {
    async fn acquire<'a>(device: &'a Device, session: &'a mut Session) -> Result<&'a mut Self, Error> {
        match session {
            Session::Setup(session) => Ok(session),
            session => session.start_setup_session(device).await.map_err(Into::into),
        }
    }
}

impl AcquireSession for LockingConfigSession {
    async fn acquire<'a>(_device: &'a Device, session: &'a mut Session) -> Result<&'a mut Self, Error> {
        match session {
            Session::LockingConfig(session) => Ok(session),
            _ => Err(Error::CommandSkipped),
        }
    }
}

//------------------------------------------------------------------------------
// Commands
//------------------------------------------------------------------------------

pub enum Command {
    /// Terminate the command executor task.
    Close,
    DeviceList(DeviceListCommand),
    Tper(PathBuf, TperCommand),
    Session(PathBuf, SessionCommand),
}

pub type CommandTx = async_channel::Sender<Command>;
pub type CommandRx = async_channel::Receiver<Command>;

// The constructors take async closures or async functions, e.g.:
//
//     Command::tper(path, discover)
//     Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
//         take_ownership(ctx, password).await
//     })
//
// The type of the context parameter must be annotated on closures. A regular
// closure returning an `async` block does not compile, because its return type
// cannot mention the lifetime of the argument.

impl Command {
    pub fn device_list(command: impl AsyncFnOnce(DeviceListContext<'_>) + Send + 'static) -> Self {
        Self::DeviceList(Box::new(move |ctx| Box::pin(command(ctx))))
    }

    pub fn tper(path: impl Into<PathBuf>, command: impl AsyncFnOnce(TperContext<'_>) + Send + 'static) -> Self {
        Self::Tper(path.into(), Box::new(move |ctx| Box::pin(command(ctx))))
    }

    /// The type of the session is inferred from the parameter of the `command`.
    pub fn session<S: AcquireSession>(
        path: impl Into<PathBuf>,
        command: impl AsyncFnOnce(SessionContext<'_, S>) + Send + 'static,
    ) -> Self {
        Self::Session(
            path.into(),
            Box::new(move |ctx| Box::pin(async move { command(ctx.acquire::<S>().await).await })),
        )
    }
}

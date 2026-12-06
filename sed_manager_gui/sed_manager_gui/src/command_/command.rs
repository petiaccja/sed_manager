//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sed_async::Runtime;
use sed_manager::{Device, Host, LockingConfigSession, SetupSession};

use crate::Error;
use crate::command_::command_executor::DeviceExecutor;
use crate::command_::update::{Update, UpdateTx};
use crate::session::Session;

//------------------------------------------------------------------------------
// Command classes
//------------------------------------------------------------------------------

/// A command that changes the set of open devices.
pub trait DeviceListCommand: Send + 'static {
    fn run(self, ctx: &mut DeviceListContext<'_>) -> impl Future<Output = ()> + Send;
}

/// A command that works on the SD or the TPer, without a tokenized session.
pub trait TperCommand: Send + 'static {
    fn run(self, ctx: &TperContext<'_>) -> impl Future<Output = Vec<Update>> + Send;
}

/// A command that needs to open or use tokenized sessions.
pub trait SessionCommand: Send + 'static {
    /// The type of session this command runs on, such as [`SetupSession`]
    /// or [`LockingConfigSession`].
    type Session: AcquireSession;

    fn run(self, ctx: &mut SessionContext<'_, Self::Session>) -> impl Future<Output = Vec<Update>> + Send;
}

//------------------------------------------------------------------------------
// Device list context
//------------------------------------------------------------------------------

pub struct DeviceListContext<'a> {
    runtime: &'a (dyn Runtime + Send + Sync),
    host: &'a Host,
    /// All known devices. `None` means the device is known, but opening it failed.
    devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
    update_tx: &'a UpdateTx,
}

impl<'a> DeviceListContext<'a> {
    pub fn new(
        runtime: &'a (dyn Runtime + Send + Sync),
        host: &'a Host,
        devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
        update_tx: &'a UpdateTx,
    ) -> Self {
        Self { runtime, host, devices_list, update_tx }
    }

    pub fn host(&self) -> &'a Host {
        self.host
    }

    pub fn runtime(&self) -> &(dyn Runtime + Send + Sync) {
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

//------------------------------------------------------------------------------
// Session acquisition
//------------------------------------------------------------------------------

/// Derives from the [`Session`] whatever specific type of session a
/// [`SessionCommand`] needs.
pub trait AcquireSession: Sized + Send + Sync + 'static {
    fn acquire<'a>(
        device: &'a Device,
        session: &'a mut Session,
    ) -> impl Future<Output = Result<&'a mut Self, Error>> + Send + 'a;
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
// Command execution utilities.
//------------------------------------------------------------------------------

pub enum Command {
    /// Terminate the command executor task.
    Close,
    DeviceList(Box<dyn ExecuteDeviceList>),
    Tper(PathBuf, Box<dyn ExecuteTper>),
    Session(PathBuf, Box<dyn ExecuteSession>),
}

pub type CommandTx = async_channel::Sender<Command>;
pub type CommandRx = async_channel::Receiver<Command>;

#[async_trait]
pub trait ExecuteDeviceList: Send {
    async fn execute(self: Box<Self>, ctx: &mut DeviceListContext<'_>);
}

#[async_trait]
impl<C: DeviceListCommand> ExecuteDeviceList for C {
    async fn execute(self: Box<Self>, ctx: &mut DeviceListContext<'_>) {
        (*self).run(ctx).await;
    }
}

#[async_trait]
pub trait ExecuteTper: Send {
    async fn execute(self: Box<Self>, path: &Path, device: &Device, update_tx: &UpdateTx);
}

#[async_trait]
impl<C: TperCommand> ExecuteTper for C {
    async fn execute(self: Box<Self>, path: &Path, device: &Device, update_tx: &UpdateTx) {
        let ctx = TperContext::new(path, device, update_tx);
        for update in (*self).run(&ctx).await {
            let _: Result<_, _> = update_tx.send(update).await;
        }
    }
}

#[async_trait]
pub trait ExecuteSession: Send {
    async fn execute(self: Box<Self>, path: &Path, device: &Device, session: &mut Session, update_tx: &UpdateTx);
}

#[async_trait]
impl<C: SessionCommand> ExecuteSession for C {
    async fn execute(self: Box<Self>, path: &Path, device: &Device, session: &mut Session, update_tx: &UpdateTx) {
        let session = C::Session::acquire(device, session).await;
        let mut ctx = SessionContext::new(path, device, session, update_tx);
        for update in (*self).run(&mut ctx).await {
            let _: Result<_, _> = update_tx.send(update).await;
        }
    }
}

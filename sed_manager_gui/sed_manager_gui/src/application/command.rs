//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use sed_async::PolyRuntime;
use sed_manager::{Device, Host, LockingConfigSession, SetupSession};

use crate::Error;
use crate::application::command_executor::DeviceExecutor;
use crate::application::update::{DeviceUpdateTx, Update, UpdateDevice, UpdateDeviceList, UpdateTx};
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
    fn run(self, ctx: &TperContext<'_>) -> impl Future<Output = Box<dyn UpdateDevice + Send>> + Send;
}

/// A command that needs to open or use tokenized sessions.
pub trait SessionCommand: Send + 'static {
    /// The type of session this command runs on, such as [`SetupSession`]
    /// or [`LockingConfigSession`].
    type Session: AcquireSession;

    fn run(
        self,
        ctx: &mut SessionContext<'_, Self::Session>,
    ) -> impl Future<Output = Box<dyn UpdateDevice + Send>> + Send;
}

//------------------------------------------------------------------------------
// Device list context
//------------------------------------------------------------------------------

pub struct DeviceListContext<'a> {
    runtime: &'a Arc<PolyRuntime>,
    host: &'a Host,
    /// All known devices. `None` means the device is known, but opening it failed.
    devices: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
    update_tx: &'a UpdateTx,
}

impl<'a> DeviceListContext<'a> {
    pub fn new(
        runtime: &'a Arc<PolyRuntime>,
        host: &'a Host,
        devices: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
        update_tx: &'a UpdateTx,
    ) -> Self {
        Self { runtime, host, devices, update_tx }
    }

    /// Query the host system for the paths of all storage devices.
    pub async fn list_devices(&self) -> Result<Vec<PathBuf>, Error> {
        self.host.list_devices().await.map_err(Into::into)
    }

    /// The paths of all known devices, including those that failed to open.
    pub fn known_devices(&self) -> Vec<PathBuf> {
        self.devices.keys().cloned().collect()
    }

    /// Whether the device is known, including if it failed to open.
    pub fn is_known(&self, path: &Path) -> bool {
        self.devices.contains_key(path)
    }

    /// Open the device and start executing its commands.
    ///
    /// The device becomes known even if opening it fails, so that a later
    /// [`close`](Self::close) can forget it.
    pub async fn open(&mut self, path: PathBuf) -> Result<(), Error> {
        if let Some(Some(_)) = self.devices.get(&path) {
            return Ok(());
        }
        match self.host.open_device(&path).await {
            Ok(device) => {
                let update_tx = DeviceUpdateTx::new(path.clone(), self.update_tx.clone());
                let executor = DeviceExecutor::new(self.runtime.clone(), device, update_tx);
                self.devices.insert(path, Some(executor));
                Ok(())
            }
            Err(err) => {
                self.devices.insert(path, None);
                Err(err.into())
            }
        }
    }

    /// Close the device and forget it.
    ///
    /// Waits for all commands queued on the device to finish.
    pub async fn close(&mut self, path: &Path) {
        if let Some(Some(executor)) = self.devices.remove(path) {
            executor.close().await;
        }
    }

    pub async fn update(&self, update: impl UpdateDeviceList + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send(Update::DeviceList(Box::new(update))).await;
    }

    pub async fn update_device(&self, path: PathBuf, update: impl UpdateDevice + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send(Update::Device(path, Box::new(update))).await;
    }
}

//------------------------------------------------------------------------------
// TPer context
//------------------------------------------------------------------------------

pub struct TperContext<'a> {
    device: &'a Device,
    update_tx: &'a DeviceUpdateTx,
}

impl<'a> TperContext<'a> {
    pub fn new(device: &'a Device, update_tx: &'a DeviceUpdateTx) -> Self {
        Self { device, update_tx }
    }

    pub fn device(&self) -> &'a Device {
        self.device
    }

    /// Send an update to the UI. Use this for updated while the the command is
    /// in flight, like command progress.
    pub async fn update(&self, update: impl UpdateDevice + Send + 'static) {
        self.update_tx.send(update.boxed()).await;
    }
}

//------------------------------------------------------------------------------
// Session context
//------------------------------------------------------------------------------

pub struct SessionContext<'a, S> {
    device: &'a Device,
    session: Result<&'a mut S, Error>,
    update_tx: &'a DeviceUpdateTx,
}

impl<'a, S> SessionContext<'a, S> {
    pub fn new(device: &'a Device, session: Result<&'a mut S, Error>, update_tx: &'a DeviceUpdateTx) -> Self {
        Self { device, session, update_tx }
    }

    pub fn device(&self) -> &'a Device {
        self.device
    }

    pub fn session(&mut self) -> Result<&mut S, Error> {
        self.session.as_deref_mut().map_err(|err| err.clone())
    }

    /// Send an update to the UI. Use this for updated while the the command is
    /// in flight, like command progress.
    pub async fn update(&self, update: impl UpdateDevice + Send + 'static) {
        self.update_tx.send(Box::new(update)).await;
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
    DeviceList(Box<dyn ExecuteDeviceList>),
    Tper(PathBuf, Box<dyn ExecuteTper>),
    Session(PathBuf, Box<dyn ExecuteSession>),
}

impl Command {
    pub fn device_list(command: impl DeviceListCommand) -> Self {
        Self::DeviceList(Box::new(command))
    }

    pub fn tper(device: PathBuf, command: impl TperCommand) -> Self {
        Self::Tper(device, Box::new(command))
    }

    pub fn session(device: PathBuf, command: impl SessionCommand) -> Self {
        Self::Session(device, Box::new(command))
    }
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
    async fn execute(self: Box<Self>, device: &Device, update_tx: &DeviceUpdateTx);
}

#[async_trait]
impl<C: TperCommand> ExecuteTper for C {
    async fn execute(self: Box<Self>, device: &Device, update_tx: &DeviceUpdateTx) {
        let ctx = TperContext::new(device, update_tx);
        let update = (*self).run(&ctx).await;
        update_tx.send(update).await;
    }
}

#[async_trait]
pub trait ExecuteSession: Send {
    async fn execute(self: Box<Self>, device: &Device, session: &mut Session, update_tx: &DeviceUpdateTx);
}

#[async_trait]
impl<C: SessionCommand> ExecuteSession for C {
    async fn execute(self: Box<Self>, device: &Device, session: &mut Session, update_tx: &DeviceUpdateTx) {
        let session = C::Session::acquire(device, session).await;
        let mut ctx = SessionContext::new(device, session, update_tx);
        let update = (*self).run(&mut ctx).await;
        update_tx.send(update).await;
    }
}

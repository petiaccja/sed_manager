//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use futures::future::LocalBoxFuture;
use sed_async::LocalRuntime;
use sed_manager::{Device, Host, LockingConfigSession, SetupSession};
use tracing::{Span, warn};

use crate::Error;
use crate::command_::command_executor::DeviceExecutor;
use crate::command_::update::{DeviceListUpdateContext, DeviceUpdateContext, GeneralUpdateContext, Update, UpdateTx};
use crate::session::Session;

//------------------------------------------------------------------------------
// Command classes
//------------------------------------------------------------------------------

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
    devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
    update_tx: &'a UpdateTx,
    span: &'a Span,
}

impl<'a> DeviceListContext<'a> {
    pub fn new(
        runtime: &'a dyn LocalRuntime,
        host: &'a Host,
        devices_list: &'a mut HashMap<PathBuf, Option<DeviceExecutor>>,
        update_tx: &'a UpdateTx,
        span: &'a Span,
    ) -> Self {
        Self { runtime, host, devices_list, update_tx, span }
    }

    /// Get access to the devices of the host computer.
    pub fn host(&self) -> &'a Host {
        self.host
    }

    /// The async runtime on which new TPer protocol stacks and per-device
    /// command executors can be spawned.
    pub fn runtime(&self) -> &'a dyn LocalRuntime {
        self.runtime
    }

    /// The channel through which updates are sent to the UI.
    pub fn update_tx(&self) -> UpdateTx {
        self.update_tx.clone()
    }

    /// The current list of devices. Add or remove devices as necessary. For
    /// devices that could not be opened, the executor is `None`.
    pub fn device_list(&mut self) -> &mut HashMap<PathBuf, Option<DeviceExecutor>> {
        self.devices_list
    }

    /// Send a general update to the UI.
    pub async fn update_general(&self, update: impl FnOnce(GeneralUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::general(update))).await;
    }

    /// Update the device list in the UI.
    pub async fn update_device_list(&self, update: impl FnOnce(DeviceListUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::device_list(update))).await;
    }

    /// Update the device at `path` in the UI.
    pub async fn update_device(
        &self,
        path: impl Into<PathBuf>,
        update: impl FnOnce(DeviceUpdateContext<'_>) + Send + 'static,
    ) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::device(path, update))).await;
    }
}

//------------------------------------------------------------------------------
// TPer context
//------------------------------------------------------------------------------

pub struct TperContext<'a> {
    path: &'a Path,
    device: &'a Device,
    update_tx: &'a UpdateTx,
    span: &'a Span,
}

impl<'a> TperContext<'a> {
    pub fn new(path: &'a Path, device: &'a Device, update_tx: &'a UpdateTx, span: &'a Span) -> Self {
        Self { path, device, update_tx, span }
    }

    /// The path of the device this context is associated with.
    pub fn path(&self) -> &'a Path {
        self.path
    }

    /// The handle to the open device.
    pub fn device(&self) -> &'a Device {
        self.device
    }

    /// Send a general update to the UI.
    pub async fn update_general(&self, update: impl FnOnce(GeneralUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::general(update))).await;
    }

    /// Update this context's device in the UI.
    pub async fn update_device(&self, update: impl FnOnce(DeviceUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::device(self.path(), update))).await;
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
    span: &'a Span,
}

impl<'a, S> SessionContext<'a, S> {
    pub fn new(
        path: &'a Path,
        device: &'a Device,
        session: Result<&'a mut S, Error>,
        update_tx: &'a UpdateTx,
        span: &'a Span,
    ) -> Self {
        Self { path, device, session, update_tx, span }
    }

    /// The path of the device this context is associated with.
    pub fn path(&self) -> &'a Path {
        self.path
    }

    /// The handle to the open device.
    pub fn device(&self) -> &'a Device {
        self.device
    }

    /// The session opened on the TPer. In case the session could not be opened
    /// (e.g. due to SP being busy), the error during open is returned.
    pub fn session(&mut self) -> Result<&mut S, Error> {
        self.session.as_deref_mut().map_err(|err| err.clone())
    }
    /// Return both the device and the session. See [`Self::device`] and [`Self::session`].
    pub fn device_and_session(&mut self) -> (&'a Device, Result<&mut S, Error>) {
        // This is necessary because `self` cannot be borrowed twice. It's a
        // kinda ugly solution, would be nice to do something better.
        (self.device, self.session.as_deref_mut().map_err(|err| err.clone()))
    }

    /// Send a general update to the UI.
    pub async fn update_general(&self, update: impl FnOnce(GeneralUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::general(update))).await;
    }

    /// Update this context's device in the UI.
    pub async fn update_device(&self, update: impl FnOnce(DeviceUpdateContext<'_>) + Send + 'static) {
        let _: Result<_, _> = self.update_tx.send((self.span.clone(), Update::device(self.path(), update))).await;
    }
}

impl<'a> SessionContext<'a, Session> {
    /// Start more specific sessions, like a [`SetupSession`] or a [`LockingConfigSession`].
    pub async fn acquire<S: AcquireSession>(self) -> SessionContext<'a, S> {
        let Self { path, device, session, update_tx, span } = self;
        let session = match session {
            Ok(session) => S::acquire(device, session).await,
            Err(err) => Err(err),
        };
        SessionContext { path, device, session, update_tx, span }
    }
}

//------------------------------------------------------------------------------
// Session acquisition
//------------------------------------------------------------------------------

/// Start a more specific session that is needed by a [`SessionCommand`].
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
            _ => Err(Error::MismatchedSession { expected: "LockingConfigSession" }),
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

/// The sending side of the command queue. Each command is sent together with
/// the span that it is traced under.
pub type CommandTx = async_channel::Sender<(Span, Command)>;
pub type CommandRx = async_channel::Receiver<(Span, Command)>;

impl Command {
    pub fn device_list(command: impl AsyncFnOnce(DeviceListContext<'_>) + Send + 'static) -> Self {
        Self::DeviceList(Box::new(move |ctx| Box::pin(command(ctx))))
    }

    pub fn tper(path: impl Into<PathBuf>, command: impl AsyncFnOnce(TperContext<'_>) + Send + 'static) -> Self {
        Self::Tper(path.into(), Box::new(move |ctx| Box::pin(command(ctx))))
    }
    pub fn session<S: AcquireSession>(
        path: impl Into<PathBuf>,
        command: impl AsyncFnOnce(SessionContext<'_, S>) + Send + 'static,
    ) -> Self {
        Self::Session(
            path.into(),
            Box::new(move |ctx| {
                Box::pin(async move {
                    let ctx = ctx.acquire::<S>().await;
                    match ctx.session {
                        Err(err @ Error::MismatchedSession { .. }) => warn!(%err, "command_skipped"),
                        _ => command(ctx).await,
                    }
                })
            }),
        )
    }
}

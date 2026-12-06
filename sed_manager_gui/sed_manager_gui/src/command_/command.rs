//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::marker::PhantomData;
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
    fn run(self, ctx: DeviceListContext<'_>) -> impl Future<Output = ()> + Send;
}

/// A command that works on the SD or the TPer, without a tokenized session.
pub trait TperCommand: Send + 'static {
    fn run(self, ctx: TperContext<'_>) -> impl Future<Output = ()> + Send;
}

/// A command that needs to open or use tokenized sessions.
pub trait SessionCommand: Send + 'static {
    /// The type of session this command runs on, such as [`SetupSession`]
    /// or [`LockingConfigSession`].
    type Session: AcquireSession;

    fn run(self, ctx: SessionContext<'_, Self::Session>) -> impl Future<Output = ()> + Send;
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
    async fn execute(self: Box<Self>, ctx: DeviceListContext<'_>);
}

#[async_trait]
pub trait ExecuteTper: Send {
    async fn execute(self: Box<Self>, ctx: TperContext<'_>);
}

#[async_trait]
pub trait ExecuteSession: Send {
    async fn execute(self: Box<Self>, ctx: SessionContext<'_, Session>);
}

// Commands implemented as structs.

#[async_trait]
impl<C: DeviceListCommand> ExecuteDeviceList for C {
    async fn execute(self: Box<Self>, ctx: DeviceListContext<'_>) {
        (*self).run(ctx).await;
    }
}

#[async_trait]
impl<C: TperCommand> ExecuteTper for C {
    async fn execute(self: Box<Self>, ctx: TperContext<'_>) {
        (*self).run(ctx).await;
    }
}

#[async_trait]
impl<C: SessionCommand> ExecuteSession for C {
    async fn execute(self: Box<Self>, ctx: SessionContext<'_, Session>) {
        let ctx = ctx.acquire().await;
        (*self).run(ctx).await;
    }
}

//------------------------------------------------------------------------------
// Commands implemented as async closures
//------------------------------------------------------------------------------

// The context borrows from the executor, so the future returned by a command
// closure borrows from its argument and is a different type for each lifetime.
// A plain `F: FnOnce(Ctx<'_>) -> Fut` bound cannot express this, because `Fut`
// is chosen before the lifetime. The helper traits below take the lifetime as
// a trait parameter, which lets `Fut` depend on it, and also lets us require
// that `Fut` is `Send`, which `AsyncFnOnce` bounds cannot do on stable Rust.
//
// The closures are wrapped in dedicated types instead of getting blanket impls
// of `Execute*`, because the blanket impls would overlap with the ones above
// (and, for sessions, `S` would be unconstrained).
//
// Closures must be `async` closures (`async move |ctx: Ctx<'_, ..>| ..`) or
// named async functions. A regular closure returning an `async` block does not
// compile, because its return type cannot mention the argument's lifetime.
// The type of the context parameter must be annotated.

pub trait DeviceListFn<'a>: Send + 'static {
    type Fut: Future<Output = ()> + Send + 'a;
    fn call(self, ctx: DeviceListContext<'a>) -> Self::Fut;
}

impl<'a, F, Fut> DeviceListFn<'a> for F
where
    F: FnOnce(DeviceListContext<'a>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'a,
{
    type Fut = Fut;
    fn call(self, ctx: DeviceListContext<'a>) -> Fut {
        self(ctx)
    }
}

pub trait TperFn<'a>: Send + 'static {
    type Fut: Future<Output = ()> + Send + 'a;
    fn call(self, ctx: TperContext<'a>) -> Self::Fut;
}

impl<'a, F, Fut> TperFn<'a> for F
where
    F: FnOnce(TperContext<'a>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'a,
{
    type Fut = Fut;
    fn call(self, ctx: TperContext<'a>) -> Fut {
        self(ctx)
    }
}

pub trait SessionFn<'a, S: 'a>: Send + 'static {
    type Fut: Future<Output = ()> + Send + 'a;
    fn call(self, ctx: SessionContext<'a, S>) -> Self::Fut;
}

impl<'a, S: 'a, F, Fut> SessionFn<'a, S> for F
where
    F: FnOnce(SessionContext<'a, S>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'a,
{
    type Fut = Fut;
    fn call(self, ctx: SessionContext<'a, S>) -> Fut {
        self(ctx)
    }
}

struct DeviceListClosure<F>(F);
struct TperClosure<F>(F);
struct SessionClosure<S, F>(F, PhantomData<fn() -> S>);

#[async_trait]
impl<F> ExecuteDeviceList for DeviceListClosure<F>
where
    F: for<'a> DeviceListFn<'a>,
{
    async fn execute(self: Box<Self>, ctx: DeviceListContext<'_>) {
        self.0.call(ctx).await;
    }
}

#[async_trait]
impl<F> ExecuteTper for TperClosure<F>
where
    F: for<'a> TperFn<'a>,
{
    async fn execute(self: Box<Self>, ctx: TperContext<'_>) {
        self.0.call(ctx).await;
    }
}

#[async_trait]
impl<S, F> ExecuteSession for SessionClosure<S, F>
where
    S: AcquireSession,
    F: for<'a> SessionFn<'a, S>,
{
    async fn execute(self: Box<Self>, ctx: SessionContext<'_, Session>) {
        let ctx = ctx.acquire::<S>().await;
        self.0.call(ctx).await;
    }
}

impl Command {
    /// A device list command from a struct.
    pub fn device_list(command: impl DeviceListCommand) -> Self {
        Self::DeviceList(Box::new(command))
    }

    /// A TPer command from a struct.
    pub fn tper(path: impl Into<PathBuf>, command: impl TperCommand) -> Self {
        Self::Tper(path.into(), Box::new(command))
    }

    /// A session command from a struct.
    pub fn session(path: impl Into<PathBuf>, command: impl SessionCommand) -> Self {
        Self::Session(path.into(), Box::new(command))
    }

    /// A device list command from an async closure or function.
    pub fn device_list_fn<F: for<'a> DeviceListFn<'a>>(command: F) -> Self {
        Self::DeviceList(Box::new(DeviceListClosure(command)))
    }

    /// A TPer command from an async closure or function.
    pub fn tper_fn<F: for<'a> TperFn<'a>>(path: impl Into<PathBuf>, command: F) -> Self {
        Self::Tper(path.into(), Box::new(TperClosure(command)))
    }

    /// A session command from an async closure or function. The type of the
    /// session is inferred from the closure's parameter.
    pub fn session_fn<S, F>(path: impl Into<PathBuf>, command: F) -> Self
    where
        S: AcquireSession,
        F: for<'a> SessionFn<'a, S>,
    {
        Self::Session(path.into(), Box::new(SessionClosure(command, PhantomData)))
    }
}

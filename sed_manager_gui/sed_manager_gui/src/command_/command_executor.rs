//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::join;
use sed_async::{JoinHandle, LocalRuntime, LocalRuntimeExt as _};
use sed_manager::{Device, Host};
use tracing::{Instrument, Span, instrument, warn};

use crate::command_::command::{Command, CommandRx, CommandTx, DeviceListContext, SessionCommand, TperCommand};
use crate::command_::update::UpdateTx;
use crate::command_::{DeviceUpdateContext, SessionContext, TperContext, Update};
use crate::session::Session;

/// Executes commands triggered by UI callbacks.
///
/// The commands are split into two stages: the first stage interacts with the
/// backend (i.e. [`sed_manager`] crate), the second stage forwards the results
/// to the UI data model.
///
/// The commands are subject to scheduling rules:
/// - Commands that update the device list, commands on the SD/TPer, and
///   commands on a session run in three separate queues.
/// - The three command queues all run one command at a time (i.e. no
///   concurrent commands).
/// - While a device list command is executing, no TPer or session commands are
///   dispatched.
/// - Different devices execute their commands independently.
///
/// These rules ensure that commands don't interfere with each other, but it
/// still allows for interrupting session commands via a stack reset.
pub struct CommandExecutor {
    host: Host,
    command_tx: CommandTx,
    command_rx: CommandRx,
    update_tx: UpdateTx,
}

impl CommandExecutor {
    pub fn new(host: Host, update_tx: UpdateTx) -> Self {
        let (command_tx, command_rx) = async_channel::unbounded();
        Self { host, command_tx, command_rx, update_tx }
    }

    /// Use this channel to send commands the executor. [`Self::execute_commands`]
    /// is listening and executing these commands.
    pub fn sender(&self) -> CommandTx {
        self.command_tx.clone()
    }

    /// Execute the commands received on the channel returned by [`Self::sender`].
    ///
    /// Issue a [`Command::Close`] to terminate [`Self::execute_commands`].
    /// Dropping all senders will also terminate the execution loop, but that
    /// may be impractical.
    ///
    /// When the execution loop is terminated, all per-device execution loops
    /// are terminated too. For both this queue and the per-device queue,
    /// in-flight commands are cleanly run to a finish, leaving the device in
    /// a consistent state.
    ///
    /// The `runtime` is used to spawn per-device work, like TPer protocols and
    /// per-device command queues. This will typically be the same runtime you
    /// spawn [`Self::execute_commands`] on, though this is not strictly
    /// necessary.
    pub async fn execute_commands(self, runtime: Rc<dyn LocalRuntime>) {
        let Self { host, command_tx: _, command_rx, update_tx } = self;
        let mut devices: HashMap<PathBuf, Option<DeviceExecutor>> = HashMap::new();
        while let Ok((span, command)) = command_rx.recv().await {
            match command {
                Command::Close => break,
                Command::DeviceList(command) => {
                    let ctx = DeviceListContext::new(&*runtime, &host, &mut devices, &update_tx, &span);
                    command(ctx).instrument(span.clone()).await;
                }
                Command::Tper(path, command) => match devices.get(&path) {
                    Some(Some(device)) => device.enqueue_tper(span, command).await,
                    _ => warn!(device = %path.display(), "TPer command dropped: device is not open"),
                },
                Command::Session(path, command) => match devices.get(&path) {
                    Some(Some(device)) => device.enqueue_session(span, command).await,
                    _ => warn!(device = %path.display(), "session command dropped: device is not open"),
                },
            }
        }

        for device in devices.into_values().flatten() {
            device.close().await;
        }
    }
}

/// Execute the TPer and session commands aimed at a single device.
///
/// The TPer commands and session commands run in two separate lanes. Within
/// their lanes, the commands are serialized, but the two lanes run
/// concurrently. This enables interrupting the session lane with TPer commands
/// like a stack reset.
pub struct DeviceExecutor {
    tper_command_tx: async_channel::Sender<(Span, TperCommand)>,
    session_command_tx: async_channel::Sender<(Span, SessionCommand)>,
    task: JoinHandle<()>,
}

impl DeviceExecutor {
    pub fn new(runtime: &dyn LocalRuntime, path: PathBuf, device: Device, update_tx: UpdateTx) -> Self {
        let (tper_command_tx, tper_command_rx) = async_channel::unbounded();
        let (session_command_tx, session_command_rx) = async_channel::unbounded();
        let task =
            runtime.spawn_local(Self::execute_commands(path, device, update_tx, tper_command_rx, session_command_rx));
        Self { tper_command_tx, session_command_tx, task }
    }

    async fn enqueue_tper(&self, span: Span, command: TperCommand) {
        let _: Result<_, _> = self.tper_command_tx.send((span, command)).await;
    }

    async fn enqueue_session(&self, span: Span, command: SessionCommand) {
        let _: Result<_, _> = self.session_command_tx.send((span, command)).await;
    }

    pub async fn close(self) {
        let Self { tper_command_tx, session_command_tx, task } = self;
        drop((tper_command_tx, session_command_tx));
        let _: Result<_, _> = task.await;
    }

    async fn execute_commands(
        path: PathBuf,
        device: Device,
        update_tx: UpdateTx,
        tper_command_rx: async_channel::Receiver<(Span, TperCommand)>,
        session_command_rx: async_channel::Receiver<(Span, SessionCommand)>,
    ) {
        let tper_lane = async {
            while let Ok((span, command)) = tper_command_rx.recv().await {
                let ctx = TperContext::new(&path, &device, &update_tx, &span);
                send_flag_update(&path, &update_tx, &span, set_tper_busy, true).await;
                command(ctx).instrument(span.clone()).await;
                send_flag_update(&path, &update_tx, &span, set_tper_busy, !tper_command_rx.is_empty()).await;
            }
        };
        let session_lane = async {
            let mut session = Session::default();
            while let Ok((span, command)) = session_command_rx.recv().await {
                let ctx = SessionContext::new(&path, &device, Ok(&mut session), &update_tx, &span);
                send_flag_update(&path, &update_tx, &span, set_session_busy, true).await;
                command(ctx).instrument(span.clone()).await;
                let active = matches!(session, Session::LockingConfig(_));
                send_flag_update(&path, &update_tx, &span, set_secondary_session_active, active).await;
                send_flag_update(&path, &update_tx, &span, set_session_busy, !session_command_rx.is_empty()).await;
            }
            let _: Result<_, _> = session.close().await;
        };
        join!(tper_lane, session_lane);
        device.close().await;
    }
}

async fn send_flag_update(
    path: &Path,
    update_tx: &UpdateTx,
    span: &Span,
    update: impl FnOnce(DeviceUpdateContext<'_>, bool) + Send + 'static,
    flag: bool,
) {
    let _: Result<_, _> = update_tx.send((span.clone(), Update::device(path, move |ctx| update(ctx, flag)))).await;
}

#[instrument(skip(ctx))]
pub fn set_tper_busy(mut ctx: DeviceUpdateContext<'_>, busy: bool) {
    ctx.device().command_status.tper_busy = busy;
}

#[instrument(skip(ctx))]
pub fn set_session_busy(mut ctx: DeviceUpdateContext<'_>, busy: bool) {
    ctx.device().command_status.session_busy = busy;
}

#[instrument(skip(ctx))]
pub fn set_secondary_session_active(mut ctx: DeviceUpdateContext<'_>, active: bool) {
    ctx.device().command_status.secondary_session_active = active;
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use futures::join;
use sed_async::{PolyJoinHandle, PolyRuntime, Runtime};
use sed_manager::{Device, Host};
use tracing::warn;

use crate::application::command::{
    Command, CommandTx, DeviceListCommand, DeviceListContext, ExecuteSession, ExecuteTper, SessionCommand, TperCommand,
};
use crate::application::update::{DeviceUpdateTx, UpdateTx};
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
    command_tx: CommandTx,
    task: PolyJoinHandle<()>,
}

impl CommandExecutor {
    pub fn new(runtime: Arc<PolyRuntime>, host: Host, update_tx: UpdateTx) -> Self {
        let (command_tx, command_rx) = async_channel::unbounded();
        let task = runtime.clone().spawn(Self::execute_commands(runtime, host, command_rx, update_tx));
        Self { command_tx, task }
    }

    pub fn sender(&self) -> CommandTx {
        self.command_tx.clone()
    }

    pub fn enqueue_device_list(&self, command: impl DeviceListCommand) {
        self.submit(Command::device_list(command));
    }

    pub fn enqueue_tper(&self, device: PathBuf, command: impl TperCommand) {
        self.submit(Command::tper(device, command));
    }

    pub fn enqueue_session(&self, device: PathBuf, command: impl SessionCommand) {
        self.submit(Command::session(device, command));
    }

    pub fn submit(&self, command: Command) {
        let _: Result<_, _> = self.command_tx.try_send(command);
    }

    pub async fn close(self) {
        let Self { command_tx, task } = self;
        drop(command_tx);
        let _: Result<_, _> = task.await;
    }

    async fn execute_commands(
        runtime: Arc<PolyRuntime>,
        host: Host,
        command_rx: async_channel::Receiver<Command>,
        update_tx: UpdateTx,
    ) {
        let mut devices: HashMap<PathBuf, Option<DeviceExecutor>> = HashMap::new();
        while let Ok(command) = command_rx.recv().await {
            match command {
                Command::DeviceList(command) => {
                    let mut ctx = DeviceListContext::new(&runtime, &host, &mut devices, &update_tx);
                    command.execute(&mut ctx).await;
                }
                Command::Tper(path, command) => match devices.get(&path) {
                    Some(Some(device)) => device.enqueue_tper(command).await,
                    _ => warn!(device = %path.display(), "TPer command dropped: device is not open"),
                },
                Command::Session(path, command) => match devices.get(&path) {
                    Some(Some(device)) => device.enqueue_session(command).await,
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
    tper_command_tx: async_channel::Sender<Box<dyn ExecuteTper>>,
    session_command_tx: async_channel::Sender<Box<dyn ExecuteSession>>,
    task: PolyJoinHandle<()>,
}

impl DeviceExecutor {
    pub fn new(runtime: Arc<PolyRuntime>, device: Device, update_tx: DeviceUpdateTx) -> Self {
        let (tper_command_tx, tper_command_rx) = async_channel::unbounded();
        let (session_command_tx, session_command_rx) = async_channel::unbounded();
        let task = runtime.spawn(Self::execute_commands(device, update_tx, tper_command_rx, session_command_rx));
        Self { tper_command_tx, session_command_tx, task }
    }

    async fn enqueue_tper(&self, command: Box<dyn ExecuteTper>) {
        let _: Result<_, _> = self.tper_command_tx.send(command).await;
    }

    async fn enqueue_session(&self, command: Box<dyn ExecuteSession>) {
        let _: Result<_, _> = self.session_command_tx.send(command).await;
    }

    pub async fn close(self) {
        let Self { tper_command_tx, session_command_tx, task } = self;
        drop((tper_command_tx, session_command_tx));
        let _: Result<_, _> = task.await;
    }

    async fn execute_commands(
        device: Device,
        update_tx: DeviceUpdateTx,
        tper_command_rx: async_channel::Receiver<Box<dyn ExecuteTper>>,
        session_command_rx: async_channel::Receiver<Box<dyn ExecuteSession>>,
    ) {
        let tper_lane = async {
            while let Ok(command) = tper_command_rx.recv().await {
                command.execute(&device, &update_tx).await;
            }
        };
        let session_lane = async {
            let mut session = Session::default();
            while let Ok(command) = session_command_rx.recv().await {
                command.execute(&device, &mut session, &update_tx).await;
            }
            let _: Result<_, _> = session.close().await;
        };
        join!(tper_lane, session_lane);
        device.close().await;
    }
}

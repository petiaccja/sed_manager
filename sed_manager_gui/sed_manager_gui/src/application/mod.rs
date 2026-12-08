//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::path::PathBuf;
use std::rc::Rc;

use sed_async::LocalRuntime;
use sed_manager::{Host, SetupSession};
use sed_manager_gui_slint as ui;
use slint::ComponentHandle;
use tracing::info_span;

use crate::{
    application::{
        device_list_commands::{close_device, scan_devices},
        general_updates::toast_error,
        setup_session_commands::{convert_password, take_ownership},
    },
    command_::{
        Command, CommandExecutor, CommandTx, DeviceListContext, SessionContext, Update, UpdateExecutor, UpdateTx,
    },
    toast::ToastQueue,
};

pub mod device_list_commands;
pub mod device_list_updates;
pub mod device_updates;
pub mod general_updates;
pub mod locking_session_commands;
pub mod setup_session_commands;

/// Create the application. The [`UpdateLoop`] must run on the UI thread, while
/// the [`CommandLoop`] can be sent to any thread that runs a [`LocalRuntime`].
pub fn create_application(
    host: Host,
    main_window: ui::MainWindow,
) -> (CommandLoop, UpdateLoop, CommandLoopCancellation) {
    let (update_tx, update_rx) = async_channel::unbounded();
    let toast_queue = ToastQueue::new(main_window.clone_strong());
    let command_executor = CommandExecutor::new(host, update_tx.clone());
    let command_tx = command_executor.sender();
    let update_executor = UpdateExecutor::new(toast_queue, update_rx, command_tx.clone());
    main_window.set_devices(update_executor.model());
    let cancellation = CommandLoopCancellation { tx: command_tx.clone() };

    register_callbacks(&main_window, command_tx, update_tx);

    (CommandLoop { executor: command_executor }, UpdateLoop { executor: update_executor }, cancellation)
}

pub struct CommandLoop {
    executor: CommandExecutor,
}

impl CommandLoop {
    /// Run the command loop until it is cancelled. Must be polled by `runtime`.
    pub async fn run(self, runtime: Rc<dyn LocalRuntime>) {
        self.executor.execute_commands(runtime).await;
    }
}

pub struct CommandLoopCancellation {
    tx: CommandTx,
}

impl CommandLoopCancellation {
    pub fn cancel(self) {
        let _: Result<_, _> = self.tx.try_send(Command::Close);
    }
}

pub struct UpdateLoop {
    executor: UpdateExecutor,
}

impl UpdateLoop {
    pub async fn run(self) {
        self.executor.execute_updates().await;
    }
}

fn register_callbacks(main_window: &ui::MainWindow, command_tx: CommandTx, update_tx: UpdateTx) {
    {
        let command_tx = command_tx.clone();
        main_window.on_scan(move || {
            let _span = info_span!("on_scan").entered();
            let _ = command_tx.try_send(Command::device_list(scan_devices));
        });
    }

    {
        let command_tx = command_tx.clone();
        main_window.on_close_device(move |path| {
            let _span = info_span!("on_close_device", %path).entered();
            let path = PathBuf::from(String::from(path));
            let _ = command_tx
                .try_send(Command::device_list(async move |ctx: DeviceListContext<'_>| close_device(ctx, path).await));
        });
    }

    {
        let (command_tx, update_tx) = (command_tx.clone(), update_tx.clone());
        main_window.on_take_owneship(move |path, password| {
            let _span = info_span!("on_take_owneship", %path).entered();
            let path = PathBuf::from(String::from(path));
            match convert_password(&password) {
                Ok(password) => {
                    let command = Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                        take_ownership(ctx, password).await
                    });
                    let _ = command_tx.try_send(command);
                }
                Err(err) => {
                    let _ = update_tx.try_send(Update::general(|ctx| toast_error(ctx, "Couldn't take ownership", err)));
                }
            };
        });
    }
}

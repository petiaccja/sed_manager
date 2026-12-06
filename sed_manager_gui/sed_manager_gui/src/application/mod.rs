//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::{path::PathBuf, sync::Arc};

use sed_async::Runtime;
use sed_manager::{Host, SetupSession};
use sed_manager_gui_slint as ui;
use slint::ComponentHandle;

use crate::{
    application::{
        device_list_commands::{CloseDevice, ScanDevices},
        general_updates::Toast,
        setup_session_commands::{convert_password, take_ownership},
    },
    command_::{Command, CommandExecutor, CommandTx, SessionContext, UpdateExecutor, UpdateTx},
    toast::ToastQueue,
};

pub mod device_list_commands;
pub mod device_list_updates;
pub mod device_updates;
pub mod general_updates;
pub mod locking_session_commands;
pub mod setup_session_commands;

pub fn create_application<R: Runtime + Send + Sync + 'static>(
    host: Host,
    main_window: ui::MainWindow,
    runtime: Arc<R>,
) -> (CommandLoop, UpdateLoop, CommandLoopCancellation) {
    let (update_tx, update_rx) = async_channel::unbounded();
    let toast_queue = ToastQueue::new(main_window.clone_strong());
    let command_executor = CommandExecutor::new(runtime.clone(), host, update_tx.clone());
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
    pub async fn run(self) {
        self.executor.execute_commands().await;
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
            let _ = command_tx.try_send(Command::DeviceList(Box::new(ScanDevices)));
        });
    }

    {
        let command_tx = command_tx.clone();
        main_window.on_close_device(move |path| {
            let path = PathBuf::from(String::from(path));
            let _ = command_tx.try_send(Command::DeviceList(Box::new(CloseDevice(path))));
        });
    }

    {
        let (command_tx, update_tx) = (command_tx.clone(), update_tx.clone());
        main_window.on_take_owneship(move |path, password| {
            let path = PathBuf::from(String::from(path));
            match convert_password(&password) {
                Ok(password) => {
                    let command = Command::session_fn(path, async move |ctx: SessionContext<'_, SetupSession>| {
                        take_ownership(ctx, password).await
                    });
                    let _ = command_tx.try_send(command);
                }
                Err(err) => {
                    let _ = update_tx.try_send(Toast::error("Couldn't take ownership", err).into());
                }
            };
        });
    }
}

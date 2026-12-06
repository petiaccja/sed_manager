//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::{path::PathBuf, sync::Arc};

use sed_async::{JoinHandle, Runtime, RuntimeExt as _};
use sed_manager::Host;
use sed_manager_gui_slint as ui;
use slint::ComponentHandle;

use crate::{
    application::{
        device_list_commands::{CloseDevice, ScanDevices},
        setup_session_commands::TakeOwnership,
    },
    command_::{Command, CommandExecutor, CommandTx, UpdateExecutor, UpdateTx},
    toast::ToastQueue,
};

pub mod device_list_commands;
pub mod device_list_updates;
pub mod device_updates;
pub mod general_updates;
pub mod locking_session_commands;
pub mod setup_session_commands;

pub struct Application {
    command_tx: CommandTx,
    command_task: JoinHandle<()>,
}

impl Application {
    pub fn new<R: Runtime + Send + Sync + 'static>(
        runtime: Arc<R>,
        host: Host,
        main_window: ui::MainWindow,
    ) -> Result<Self, slint::EventLoopError> {
        let (update_tx, update_rx) = async_channel::unbounded();
        let toast_queue = ToastQueue::new(main_window.clone_strong());
        let command_executor = CommandExecutor::new(runtime.clone(), host, update_tx.clone());
        let command_tx = command_executor.sender();
        let update_executor = UpdateExecutor::new(toast_queue, update_rx, command_tx.clone());
        main_window.set_devices(update_executor.model());

        Self::register_callbacks(&main_window, command_tx.clone(), update_tx);
        let _ = slint::spawn_local(update_executor.execute_updates())?;
        let command_task = runtime.spawn(command_executor.execute_commands());

        Ok(Self { command_tx, command_task })
    }

    pub async fn close(self) {
        let _: Result<_, _> = self.command_tx.send(Command::Close).await;
        let _: Result<_, _> = self.command_task.await;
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
                match TakeOwnership::new(password) {
                    Ok(command) => {
                        let _ = command_tx.try_send(Command::Session(path, Box::new(command)));
                    }
                    Err(update) => {
                        let _ = update_tx.try_send(update);
                    }
                };
            });
        }
    }
}

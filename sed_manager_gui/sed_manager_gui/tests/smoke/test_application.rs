//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::{rc::Rc, time::Duration};

use sed_async::{JoinHandle, LocalRuntimeExt as _, SlintRuntime};
use sed_manager::Host;
use sed_manager_gui::application::create_application;
use sed_manager_gui::command::{Command, CommandTx};
use sed_manager_gui_slint as ui;
use slint::ComponentHandle as _;
use tracing::Span;

use crate::driver::Driver;

pub struct TestApplication {
    command_tx: CommandTx,
    command_task: Option<JoinHandle<()>>,
    driver: Driver<ui::MainWindow>,
}

impl TestApplication {
    pub fn new() -> Self {
        let runtime = Rc::new(SlintRuntime);
        let main_window = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), main_window.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());
        let driver = Driver::new(main_window, Duration::from_secs(5));
        Self { command_tx, command_task: Some(command_task), driver }
    }

    pub async fn close(mut self) {
        self.command_tx.send((Span::none(), Command::Close)).await.unwrap();
        if let Some(command_task) = self.command_task.take() {
            command_task.await.unwrap();
        }
    }

    pub fn driver(&self) -> &Driver<ui::MainWindow> {
        &self.driver
    }
}

impl Drop for TestApplication {
    fn drop(&mut self) {
        let _: Result<_, _> = self.command_tx.try_send((Span::none(), Command::Close));
    }
}

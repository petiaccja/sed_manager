//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::rc::Rc;
use std::time::Duration;

use rstest::rstest;
use sed_async::{LocalRuntimeExt as _, SlintRuntime};
use sed_manager::Host;
use sed_manager_gui::application::create_application;
use sed_manager_gui::command::Command;
use sed_manager_gui_slint as ui;
#[cfg(test)]
use sed_spec::ssc::Ssc;
use slint::ComponentHandle as _;
use tracing::Span;

pub use crate::driver::Driver;
use crate::shared_steps::{scan_devices, select_virtual_device};
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn reset_stack(#[case] ssc: Ssc) {
    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        click_reset_stack(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

async fn click_reset_stack(ui: &Driver<ui::MainWindow>) {
    ui.check_enabled("activity-reset-stack").await.unwrap();
    ui.invoke_default_action("activity-reset-stack").unwrap();
    ui.check_appearance_toast("Stack has been reset").await.unwrap();
}

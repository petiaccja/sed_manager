//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::rc::Rc;
use std::time::Duration;

use PointerEventButton::Left;
use sed_async::{LocalRuntimeExt as _, SlintRuntime};
use sed_manager::Host;
use sed_manager_gui::application::create_application;
use sed_manager_gui::command_::Command;
use sed_manager_gui_slint as ui;
use slint::ComponentHandle as _;
use slint::platform::PointerEventButton;
use tracing::Span;

pub use crate::driver::Driver;
use crate::test_utils::run_test;

/// This test exercises the following functionality:
/// - Reset stack
#[test]
fn reset_stack_refactor() {
    run_test(|| async {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        // Scan for devices. The virtual device is sorted first because the
        // others are blocked by file OS access control.
        ui.single_click("scan-button", Left).await.unwrap();
        ui.check_appearance("device-side-bar-/dev/virtual_device/opal_2").await.unwrap();

        // Select the virtual device.
        ui.single_click("device-side-bar-/dev/virtual_device/opal_2", Left).await.unwrap();

        // Click "Reset stack" and wait for the success toast. The button is disabled
        // while the commands issued when the device was opened are still running. The
        // click is invoked synchronously, so the button can't get disabled mid-click.
        ui.check_enabled("activity-reset-stack").await.unwrap();
        ui.invoke_default_action("activity-reset-stack").unwrap();
        ui.check_appearance_toast("Stack has been reset").await.unwrap();

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

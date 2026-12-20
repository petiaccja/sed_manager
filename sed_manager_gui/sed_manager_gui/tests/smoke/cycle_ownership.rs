//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::rc::Rc;
use std::time::Duration;

use rstest::rstest;
use sed_async::{LocalRuntimeExt, SlintRuntime};
use sed_manager::Host;
use sed_manager_gui::application::create_application;
use sed_manager_gui::command_::Command;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use slint::ComponentHandle as _;
use tracing::Span;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_locking, revert_admin_sp, revert_locking_sp, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_utils::run_test;

/// This test cycles the ownership of the device, starting from factory ->
/// owned -> activated -> owned -> factory.
///
/// This test exercises the following functionalities:
/// - Take ownership
/// - Activate locking
/// - Revert (locking & everything)
#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn cycle_ownership_opal_family_refactor(#[case] ssc: Ssc) {
    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        revert_locking_sp(&ui).await;
        revert_admin_sp(ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

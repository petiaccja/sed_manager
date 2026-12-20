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
use sed_manager_gui::application::setup_session_commands::{CHANGE_PASSWORD_FAIL, CHANGE_PASSWORD_SUCCESS};
use sed_manager_gui::command::Command;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::INITIAL_SID_PASSWORD;
use slint::ComponentHandle as _;
use slint::platform::PointerEventButton::Left;
use tracing::Span;

use crate::driver::Driver;
use crate::shared_steps::{scan_devices, select_virtual_device};
use crate::test_utils::run_test;

const TEST_PASSWORD: &str = "test-password-1234";

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;

        select_authority(&ui, "SID").await;

        // Fill in the current (factory MSID) password and the new password.
        let initial_sid_password = INITIAL_SID_PASSWORD;
        let initial_password = str::from_utf8(&initial_sid_password).unwrap();
        ui.enter_text("change-password-current-password", initial_password).await.unwrap();
        ui.enter_text("new-password", TEST_PASSWORD).await.unwrap();
        ui.enter_text("repeat-password", TEST_PASSWORD).await.unwrap();

        // Submit and wait for the success toast. Click the button through accesibility as it might
        // get disabled by the time an async click reaches it.
        ui.check_enabled("change-password-submit").await.unwrap();
        ui.invoke_default_action("change-password-submit").unwrap();
        ui.check_appearance_toast(CHANGE_PASSWORD_SUCCESS).await.unwrap();

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

async fn select_authority(ui: &Driver<ui::MainWindow>, authority: &str) {
    ui.check_condition("change-password-authority", |element| {
        element.accessible_value().is_some_and(|value| !value.is_empty())
    })
    .await
    .unwrap();
    ui.single_click("change-password-authority", Left).await.unwrap();
    ui.select_combo_box_item("change-password-authority", authority).unwrap();
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;

        // Wait for the background command to populate the authority list.
        ui.check_condition("change-password-authority", |element| {
            element.accessible_value().is_some_and(|value| !value.is_empty())
        })
        .await
        .unwrap();

        // Select the SID authority. (The admin SP is selected by default.)
        ui.single_click("change-password-authority", Left).await.unwrap();
        ui.select_combo_box_item("change-password-authority", "SID").unwrap();

        // Fill in an incorrect password.
        ui.enter_text("change-password-current-password", "mhdsfgbesrhjgv").await.unwrap();
        ui.enter_text("new-password", TEST_PASSWORD).await.unwrap();
        ui.enter_text("repeat-password", TEST_PASSWORD).await.unwrap();

        // Submit and wait for the error toast. Click the button through accesibility as it might
        // get disabled by the time an async click reaches it.
        ui.check_enabled("change-password-submit").await.unwrap();
        ui.invoke_default_action("change-password-submit").unwrap();
        ui.check_appearance_toast(CHANGE_PASSWORD_FAIL).await.unwrap();

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;

        // Wait for the background command to populate the authority list.
        ui.check_condition("change-password-authority", |element| {
            element.accessible_value().is_some_and(|value| !value.is_empty())
        })
        .await
        .unwrap();

        // Select the SID authority. (The admin SP is selected by default.)
        ui.single_click("change-password-authority", Left).await.unwrap();
        ui.select_combo_box_item("change-password-authority", "SID").unwrap();

        // Fill in an incorrect password.
        let initial_sid_password = INITIAL_SID_PASSWORD;
        let initial_password = str::from_utf8(&initial_sid_password).unwrap();
        ui.enter_text("change-password-current-password", initial_password).await.unwrap();
        ui.enter_text("new-password", "736458734587345872648238256846587345782426348265").await.unwrap();
        ui.enter_text("repeat-password", "736458734587345872648238256846587345782426348265").await.unwrap();

        // Submit and wait for the error toast. Click the button through accesibility as it might
        // get disabled by the time an async click reaches it.
        ui.check_enabled("change-password-submit").await.unwrap();
        ui.invoke_default_action("change-password-submit").unwrap();
        ui.check_appearance_toast(CHANGE_PASSWORD_FAIL).await.unwrap();

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

async fn select_action_change_password(ui: &Driver<ui::MainWindow>) {
    ui.check_appearance("activity-change-password").await.unwrap();
    ui.invoke_default_action("activity-change-password").unwrap();
}

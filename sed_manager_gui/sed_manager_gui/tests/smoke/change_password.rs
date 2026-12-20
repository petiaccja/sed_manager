//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::setup_session_commands::{CHANGE_PASSWORD_FAIL, CHANGE_PASSWORD_SUCCESS};
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::INITIAL_SID_PASSWORD;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{scan_devices, select_virtual_device};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

const NEW_PASSWORD: &str = "test-password-1234";

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;
        select_authority(&ui, "SID").await;
        let initial_sid_password = INITIAL_SID_PASSWORD;
        let initial_sid_password = str::from_utf8(&initial_sid_password).unwrap();
        enter_matching_password(&ui, &initial_sid_password, &NEW_PASSWORD).await;
        submit_change_password(&ui, true).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;
        select_authority(&ui, "SID").await;
        enter_matching_password(&ui, "mhdsfgbesrhjgv", NEW_PASSWORD).await;
        submit_change_password(&ui, false).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn change_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(&ui).await;
        select_virtual_device(&ui, ssc).await;
        select_action_change_password(&ui).await;
        select_authority(&ui, "SID").await;
        let initial_sid_password = INITIAL_SID_PASSWORD;
        let initial_sid_password = str::from_utf8(&initial_sid_password).unwrap();
        enter_matching_password(&ui, initial_sid_password, "736458734587345872648238256846587345782426348265").await;
        submit_change_password(&ui, false).await;

        app.close().await;
    });
}

async fn select_action_change_password(ui: &Driver<ui::MainWindow>) {
    ui.check_appearance("activity-change-password").await.unwrap();
    ui.invoke_default_action("activity-change-password").unwrap();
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

async fn enter_matching_password(ui: &Driver<ui::MainWindow>, current_password: &str, new_password: &str) {
    ui.enter_text("change-password-current-password", current_password).await.unwrap();
    ui.enter_text("new-password", new_password).await.unwrap();
    ui.enter_text("repeat-password", new_password).await.unwrap();
}

async fn submit_change_password(ui: &Driver<ui::MainWindow>, expect_success: bool) {
    ui.check_enabled("change-password-submit").await.unwrap();
    ui.invoke_default_action("change-password-submit").unwrap();
    if expect_success {
        ui.check_appearance_toast(CHANGE_PASSWORD_SUCCESS).await.unwrap();
    } else {
        ui.check_appearance_toast(CHANGE_PASSWORD_FAIL).await.unwrap();
    }
}

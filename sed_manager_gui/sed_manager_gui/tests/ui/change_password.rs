//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::setup_session_commands::{
    CHANGE_PASSWORD_FAIL, CHANGE_PASSWORD_SUCCESS, LIST_ADMIN_AUTHORITIES_SUCCESS,
    list_secondary_sp_authorities_success,
};
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::credentials::*;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_secondary_sp_if_supported, scan_devices, select_activity, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn change_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        select_action_change_password(ui).await;
        select_authority(ui, "SID").await;
        let initial_sid_password = MSID_PASSWORD;
        let initial_sid_password = str::from_utf8(&initial_sid_password).unwrap();
        enter_matching_password(ui, initial_sid_password, str::from_utf8(&NEW_PASSWORD).unwrap()).await;
        submit_change_password(ui, true).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn change_password_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        select_action_change_password(ui).await;
        select_authority(ui, "SID").await;
        enter_matching_password(ui, str::from_utf8(&WRONG_PASSWORD).unwrap(), str::from_utf8(&NEW_PASSWORD).unwrap())
            .await;
        submit_change_password(ui, false).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn change_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        select_action_change_password(ui).await;
        select_authority(ui, "SID").await;
        let initial_sid_password = MSID_PASSWORD;
        let initial_sid_password = str::from_utf8(&initial_sid_password).unwrap();
        enter_matching_password(ui, initial_sid_password, TOO_LONG_PASSWORD).await;
        submit_change_password(ui, false).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn refresh_authorities(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        select_action_change_password(ui).await;

        // Refreshing must be possible even while the new passwords don't match.
        ui.enter_text("new-password", str::from_utf8(&NEW_PASSWORD).unwrap()).await.unwrap();
        ui.invoke_when_enabled("change-password-refresh").await.unwrap();

        // The toasts only appear for the refresh, not for the initial loading of the authorities.
        ui.check_appearance_toast(LIST_ADMIN_AUTHORITIES_SUCCESS).await.unwrap();
        ui.check_appearance_toast(&list_secondary_sp_authorities_success(Some(ssc))).await.unwrap();

        app.close().await;
    });
}

async fn select_action_change_password(ui: &Driver<ui::MainWindow>) {
    select_activity(ui, "activity-change-password").await;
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
    ui.invoke_when_enabled("change-password-submit").await.unwrap();
    if expect_success {
        ui.check_appearance_toast(CHANGE_PASSWORD_SUCCESS).await.unwrap();
    } else {
        ui.check_appearance_toast(CHANGE_PASSWORD_FAIL).await.unwrap();
    }
}

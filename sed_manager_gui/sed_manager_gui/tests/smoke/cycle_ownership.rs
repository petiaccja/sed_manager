//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::setup_session_commands::{
    ACTIVATE_SECONDARY_SP_FAIL, REVERT_DEVICE_FAIL, REVERT_DEVICE_SUCCESS, TAKE_OWNERSHIP_FAIL,
};
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::PSID_PASSWORD;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_locking, revert_admin_sp, revert_locking_sp, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn cycle_ownership_opal_family(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        revert_locking_sp(ui).await;
        revert_admin_sp(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn take_ownership_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership_rejected(ui, "736458734587345872648238256846587345782426348265").await;

        // The device is still not owned, so ownership can be taken.
        take_ownership(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn activate_locking_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking_rejected(ui, "wrong-password").await;

        // The locking SP is still inactive, so it can be activated.
        activate_locking(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::locking_sp(Ssc::OpalV2, "Locking configuration")]
#[case::entire_device(Ssc::OpalV2, "Entire device")]
fn revert_wrong_password(#[case] ssc: Ssc, #[case] scope: &'static str) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;

        submit_revert(ui, scope, None, "wrong-password").await;
        ui.check_appearance_toast(REVERT_DEVICE_FAIL).await.unwrap();
        ui.check_disappearance("confirm-popup-submit").await.unwrap();

        // Nothing was reverted, so the device is still owned and activated.
        ui.check_enabled("revert-submit").await.unwrap();
        assert!(ui.find_unique("activity-take-ownership").is_err());
        assert!(ui.find_unique("activity-activate").is_err());

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn revert_with_psid(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;

        let psid_password = PSID_PASSWORD;
        let psid_password = str::from_utf8(&psid_password).unwrap();
        submit_revert(ui, "Entire device", Some("Physical owner (PSID)"), psid_password).await;
        ui.check_appearance_toast(REVERT_DEVICE_SUCCESS).await.unwrap();
        ui.check_disappearance("confirm-popup-submit").await.unwrap();

        // Reverting the whole device restores the factory MSID password, so "Take ownership" reappears.
        ui.check_appearance("activity-take-ownership").await.unwrap();

        app.close().await;
    });
}

/// Tries to take ownership with the password, and expects it to fail.
async fn take_ownership_rejected(ui: &Driver<ui::MainWindow>, password: &str) {
    ui.single_click("activity-take-ownership", Left).await.unwrap();
    ui.enter_text("new-password", password).await.unwrap();
    ui.enter_text("repeat-password", password).await.unwrap();
    ui.check_enabled("take-ownership-submit").await.unwrap();
    ui.invoke_default_action("take-ownership-submit").unwrap();
    ui.check_appearance_toast(TAKE_OWNERSHIP_FAIL).await.unwrap();

    // The form stays, and becomes usable again.
    ui.check_enabled("take-ownership-submit").await.unwrap();
    ui.find_unique("activity-take-ownership").unwrap();
}

/// Tries to activate locking with the password, and expects it to fail.
async fn activate_locking_rejected(ui: &Driver<ui::MainWindow>, password: &str) {
    ui.single_click("activity-activate", Left).await.unwrap();
    ui.enter_text("activate-locking-password", password).await.unwrap();
    ui.check_enabled("activate-locking-submit").await.unwrap();
    ui.invoke_default_action("activate-locking-submit").unwrap();
    ui.check_appearance_toast(ACTIVATE_SECONDARY_SP_FAIL).await.unwrap();

    // The form stays, and becomes usable again.
    ui.check_enabled("activate-locking-submit").await.unwrap();
    ui.find_unique("activity-activate").unwrap();
}

/// Fills in the "Revert device" form and confirms the revert in the popup. The authority is
/// left at its default if not given.
async fn submit_revert(ui: &Driver<ui::MainWindow>, scope: &str, authority: Option<&str>, password: &str) {
    ui.single_click("activity-revert-device", Left).await.unwrap();
    ui.single_click("revert-scope", Left).await.unwrap();
    ui.select_combo_box_item("revert-scope", scope).unwrap();
    ui.check_condition("revert-scope", |element| element.accessible_value().as_deref() == Some(scope))
        .await
        .unwrap();
    if let Some(authority) = authority {
        ui.single_click("revert-authority", Left).await.unwrap();
        ui.select_combo_box_item("revert-authority", authority).unwrap();
        ui.check_condition("revert-authority", |element| element.accessible_value().as_deref() == Some(authority))
            .await
            .unwrap();
    }
    ui.enter_text("revert-password", password).await.unwrap();
    ui.check_enabled("revert-submit").await.unwrap();
    ui.invoke_default_action("revert-submit").unwrap();
    ui.check_enabled("confirm-popup-submit").await.unwrap();
    ui.invoke_default_action("confirm-popup-submit").unwrap();
}

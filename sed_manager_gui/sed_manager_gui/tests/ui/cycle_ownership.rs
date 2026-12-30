//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::setup_session_commands::{
    ACTIVATE_SECONDARY_SP_FAIL, REVERT_DEVICE_FAIL, REVERT_DEVICE_SUCCESS, TAKE_OWNERSHIP_FAIL,
};
use sed_manager_gui_slint::{self as ui, RevertScope};
use sed_spec::ssc::Ssc;
use sed_virtual_device::credentials::*;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_secondary_sp, revert_admin_sp, revert_secondary_sp, scan_devices, secondary_revert_scope, select_activity,
    select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn cycle_ownership(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp(ui).await;
        revert_secondary_sp(ui, ssc).await;
        revert_admin_sp(ui).await;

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
fn take_ownership_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership_rejected(ui, TOO_LONG_PASSWORD).await;

        // The device is still not owned, so ownership can be taken.
        take_ownership(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn activate_locking_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking_rejected(ui, str::from_utf8(&WRONG_PASSWORD).unwrap()).await;

        // The locking SP is still inactive, so it can be activated.
        activate_secondary_sp(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn revert_wrong_password(
    #[case] ssc: Ssc,
    #[values(RevertScope::Secondary, RevertScope::Everything)] scope: RevertScope,
) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp(ui).await;

        let scope = match scope {
            RevertScope::Secondary => secondary_revert_scope(ssc),
            RevertScope::Everything => "Entire device",
        };
        submit_revert(ui, scope, None, str::from_utf8(&WRONG_PASSWORD).unwrap()).await;
        ui.check_appearance_toast(REVERT_DEVICE_FAIL).await.unwrap();
        ui.check_disappearance("confirm-popup-submit").await.unwrap();

        // Nothing was reverted, so the device is still owned and activated.
        ui.check_enabled("revert-submit").await.unwrap();
        assert!(ui.find_unique("activity-take-ownership").is_err());
        assert!(ui.find_unique("activity-activate-secondary-sp").is_err());

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
#[case::kpio(Ssc::KeyPerIO)]
fn revert_with_psid(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp(ui).await;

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
    select_activity(ui, "activity-take-ownership").await;
    ui.enter_text("new-password", password).await.unwrap();
    ui.enter_text("repeat-password", password).await.unwrap();
    ui.invoke_when_enabled("take-ownership-submit").await.unwrap();
    ui.check_appearance_toast(TAKE_OWNERSHIP_FAIL).await.unwrap();

    // The form stays, and becomes usable again.
    ui.check_enabled("take-ownership-submit").await.unwrap();
    ui.find_unique("activity-take-ownership").unwrap();
}

/// Tries to activate locking with the password, and expects it to fail.
async fn activate_locking_rejected(ui: &Driver<ui::MainWindow>, password: &str) {
    select_activity(ui, "activity-activate-secondary-sp").await;
    ui.enter_text("activate-secondary-sp-password", password).await.unwrap();
    ui.invoke_when_enabled("activate-secondary-sp-submit").await.unwrap();
    ui.check_appearance_toast(ACTIVATE_SECONDARY_SP_FAIL).await.unwrap();

    // The form stays, and becomes usable again.
    ui.check_enabled("activate-secondary-sp-submit").await.unwrap();
    ui.find_unique("activity-activate-secondary-sp").unwrap();
}

/// Fills in the "Revert device" form and confirms the revert in the popup. The authority is
/// left at its default if not given.
async fn submit_revert(ui: &Driver<ui::MainWindow>, scope: &str, authority: Option<&str>, password: &str) {
    select_activity(ui, "activity-revert-device").await;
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
    ui.invoke_when_enabled("revert-submit").await.unwrap();
    ui.invoke_when_enabled("confirm-popup-submit").await.unwrap();
}

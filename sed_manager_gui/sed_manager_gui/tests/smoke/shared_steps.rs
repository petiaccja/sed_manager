//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::{
    ENTERPRISE_FILE, KPIO_FILE, OPAL_1_FILE, OPAL_2_FILE, OPALITE_FILE, PYRITE_1_FILE, PYRITE_2_FILE, RUBY_FILE,
};
use sed_manager_gui::application::locking_session_commands::LOGIN_FAIL;
use sed_manager_gui::application::setup_session_commands::{
    ACTIVATE_SECONDARY_SP_SUCCESS, REVERT_DEVICE_SUCCESS, TAKE_OWNERSHIP_SUCCESS,
};
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;

pub const TEST_PASSWORD: &str = "test-password-1234";
pub const USER1_PASSWORD: &str = "user1-password-1234";
/// Longer than the 32 bytes that fit into a password.
pub const TOO_LONG_PASSWORD: &str = "736458734587345872648238256846587345782426348265";

/// Switches to the activity given by the `accessible-id` of its button in the activity bar.
///
/// Some of the activity buttons only appear once the device's features and configuration have
/// loaded, which moves the buttons below them. An asynchronous mouse click could land on another
/// button that moved under the cursor mid-click, so the button is activated synchronously instead.
pub async fn select_activity(ui: &Driver<ui::MainWindow>, activity_id: &str) {
    ui.check_appearance(activity_id).await.unwrap();
    ui.invoke_default_action(activity_id).unwrap();
}

pub async fn scan_devices(ui: &Driver<ui::MainWindow>) {
    ui.single_click("scan-button", Left).await.unwrap();
    ui.check_condition("scan-button", |handle| handle.accessible_enabled().unwrap_or(true))
        .await
        .unwrap();
}

pub async fn select_virtual_device(ui: &Driver<ui::MainWindow>, ssc: Ssc) {
    let file_name = match ssc {
        Ssc::Enterprise => ENTERPRISE_FILE,
        Ssc::OpalV1 => OPAL_1_FILE,
        Ssc::OpalV2 => OPAL_2_FILE,
        Ssc::Opalite => OPALITE_FILE,
        Ssc::PyriteV1 => PYRITE_1_FILE,
        Ssc::PyriteV2 => PYRITE_2_FILE,
        Ssc::Ruby => RUBY_FILE,
        Ssc::KeyPerIO => KPIO_FILE,
    };
    let accessible_id = format!("device-side-bar-/dev/virtual_device/{file_name}");
    ui.check_appearance(&accessible_id).await.unwrap();
    // The devices in the side bar get reordered as their identities get loaded
    // in the background after the scan. An asynchronous mouse click could land
    // on another device that moved under the cursor mid-click, so the device is
    // selected synchronously, by its element rather than by its position.
    ui.invoke_default_action(&accessible_id).unwrap();
    ui.check_appearance("activity-take-ownership").await.unwrap();
}

pub async fn take_ownership(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Take ownership" activity and fill in the password form.
    select_activity(ui, "activity-take-ownership").await;
    ui.enter_text("new-password", TEST_PASSWORD).await.unwrap();
    ui.enter_text("repeat-password", TEST_PASSWORD).await.unwrap();

    // Submit and wait for the success toast. The submit buttons are disabled while the TPer
    // or the session is busy, so they are invoked synchronously right after they're found
    // enabled, as opposed to an asynchronous mouse click, during which they may get disabled.
    ui.check_enabled("take-ownership-submit").await.unwrap();
    ui.invoke_default_action("take-ownership-submit").unwrap();
    ui.check_appearance_toast(TAKE_OWNERSHIP_SUCCESS).await.unwrap();

    // A successful action triggers a background re-discovery, which navigates the sidebar
    // back to the "Discovery" activity once it completes. Wait for that before switching
    // activities again, or the switch may be undone by the pending re-discovery.
    ui.check_disappearance("new-password").await.unwrap();
}

pub async fn activate_locking(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Activate locking" activity and submit the owner password.
    select_activity(ui, "activity-activate").await;
    ui.enter_text("activate-locking-password", TEST_PASSWORD).await.unwrap();
    ui.check_enabled("activate-locking-submit").await.unwrap();
    ui.invoke_default_action("activate-locking-submit").unwrap();
    ui.check_appearance_toast(ACTIVATE_SECONDARY_SP_SUCCESS).await.unwrap();
    ui.check_disappearance("activate-locking-password").await.unwrap();
}

pub async fn revert_admin_sp(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Revert device" activity again, select "Everything" as the scope, and
    // revert the whole device back to its factory state.
    select_activity(ui, "activity-revert-device").await;
    ui.single_click("revert-scope", Left).await.unwrap();
    ui.select_combo_box_item("revert-scope", "Entire device").unwrap();
    ui.enter_text("revert-password", TEST_PASSWORD).await.unwrap();
    ui.check_enabled("revert-submit").await.unwrap();
    ui.invoke_default_action("revert-submit").unwrap();
    // Reverting asks for confirmation in a popup before going ahead.
    ui.check_enabled("confirm-popup-submit").await.unwrap();
    ui.invoke_default_action("confirm-popup-submit").unwrap();
    ui.check_appearance_toast(REVERT_DEVICE_SUCCESS).await.unwrap();
    ui.check_disappearance("confirm-popup-submit").await.unwrap();
    // Reverting the whole device restores the factory MSID password, so "Take ownership" reappears.
    ui.check_appearance("activity-take-ownership").await.unwrap();
}

pub async fn revert_locking_sp(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Revert device" activity and revert just the locking SP.
    select_activity(ui, "activity-revert-device").await;
    ui.single_click("revert-scope", Left).await.unwrap();
    ui.select_combo_box_item("revert-scope", "Locking configuration").unwrap();
    ui.enter_text("revert-password", TEST_PASSWORD).await.unwrap();
    ui.check_enabled("revert-submit").await.unwrap();
    ui.invoke_default_action("revert-submit").unwrap();
    // Reverting asks for confirmation in a popup before going ahead.
    ui.check_enabled("confirm-popup-submit").await.unwrap();
    ui.invoke_default_action("confirm-popup-submit").unwrap();
    ui.check_appearance_toast(REVERT_DEVICE_SUCCESS).await.unwrap();
    ui.check_disappearance("confirm-popup-submit").await.unwrap();
    ui.check_disappearance("revert-password").await.unwrap();
    // Reverting the locking SP disables locking again, so "Activate locking" reappears.
    ui.check_appearance("activity-activate").await.unwrap();
}

/// Logs in to the locking SP as the authority via the "Configure locking" activity. On failure,
/// the login panel must stay and become usable again.
pub async fn login_as(ui: &Driver<ui::MainWindow>, authority: &str, password: &str, expect_success: bool) {
    // Switch to the "Configure locking" activity and wait for the authorities to load.
    select_activity(ui, "activity-configure-locking").await;
    ui.check_condition("login-authority", |element| element.accessible_value().is_some_and(|value| !value.is_empty()))
        .await
        .unwrap();

    // Select the authority and log in.
    ui.single_click("login-authority", Left).await.unwrap();
    ui.select_combo_box_item("login-authority", authority).unwrap();
    ui.check_condition("login-authority", |element| element.accessible_value().as_deref() == Some(authority))
        .await
        .unwrap();
    ui.enter_text("login-password", password).await.unwrap();
    ui.check_enabled("login-submit").await.unwrap();
    ui.invoke_default_action("login-submit").unwrap();

    if expect_success {
        // The logout button appears when login is successful.
        ui.check_appearance("logout-submit").await.unwrap();
    } else {
        ui.check_appearance_toast(LOGIN_FAIL).await.unwrap();
        ui.check_enabled("login-submit").await.unwrap();
        assert!(ui.find_unique("logout-submit").is_err());
    }
}

pub async fn logout(ui: &Driver<ui::MainWindow>) {
    // Log back out and wait for the login panel to reappear. The logout button
    // is disabled while the session is busy, e.g. reloading after a commit.
    ui.check_enabled("logout-submit").await.unwrap();
    ui.invoke_default_action("logout-submit").unwrap();
    ui.check_appearance("login-submit").await.unwrap();
}

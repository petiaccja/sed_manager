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
use sed_virtual_device::credentials::*;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;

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
    ui.enter_text("new-password", str::from_utf8(&NEW_PASSWORD).unwrap()).await.unwrap();
    ui.enter_text("repeat-password", str::from_utf8(&NEW_PASSWORD).unwrap()).await.unwrap();

    // Submit and wait for the success toast.
    ui.invoke_when_enabled("take-ownership-submit").await.unwrap();
    ui.check_appearance_toast(TAKE_OWNERSHIP_SUCCESS).await.unwrap();

    // A successful action triggers a background re-discovery, which navigates the sidebar
    // back to the "Discovery" activity once it completes. Wait for that before switching
    // activities again, or the switch may be undone by the pending re-discovery.
    ui.check_disappearance("new-password").await.unwrap();
}

pub async fn activate_secondary_sp(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Activate Locking / Key per I/O" activity and submit the owner password.
    select_activity(ui, "activity-activate-secondary-sp").await;
    ui.enter_text("activate-secondary-sp-password", str::from_utf8(&NEW_PASSWORD).unwrap())
        .await
        .unwrap();
    ui.invoke_when_enabled("activate-secondary-sp-submit").await.unwrap();
    ui.check_appearance_toast(ACTIVATE_SECONDARY_SP_SUCCESS).await.unwrap();
    ui.check_disappearance("activate-secondary-sp-password").await.unwrap();
}

/// Activates the secondary SP if the SSC uses `Activate`. On Enterprise, the
/// Locking SP is active from the factory.
pub async fn activate_secondary_sp_if_supported(ui: &Driver<ui::MainWindow>, ssc: Ssc) {
    if ssc.activate_supported() {
        activate_secondary_sp(ui).await;
    }
}

/// The authority that can configure the locking range. Enterprise has no admins on the locking SP,
/// each band belongs to its own band master instead.
pub fn range_authority(ssc: Ssc, range_idx: usize) -> String {
    match ssc {
        Ssc::Enterprise => format!("BandMaster{range_idx}"),
        _ => "Admin1".into(),
    }
}

/// The authority that can erase the locking ranges.
pub fn erase_authority(ssc: Ssc) -> &'static str {
    match ssc {
        Ssc::Enterprise => "EraseMaster",
        _ => "Admin1",
    }
}

/// The label of the revert scope that only includes the secondary SP.
pub fn secondary_revert_scope(ssc: Ssc) -> &'static str {
    match ssc {
        Ssc::KeyPerIO => "Key per I/O configuration",
        _ => "Locking configuration",
    }
}

pub async fn revert_admin_sp(ui: &Driver<ui::MainWindow>) {
    // Switch to the "Revert device" activity again, select "Everything" as the scope, and
    // revert the whole device back to its factory state.
    select_activity(ui, "activity-revert-device").await;
    ui.single_click("revert-scope", Left).await.unwrap();
    ui.select_combo_box_item("revert-scope", "Entire device").unwrap();
    ui.enter_text("revert-password", str::from_utf8(&NEW_PASSWORD).unwrap()).await.unwrap();
    ui.invoke_when_enabled("revert-submit").await.unwrap();
    // Reverting asks for confirmation in a popup before going ahead.
    ui.invoke_when_enabled("confirm-popup-submit").await.unwrap();
    ui.check_appearance_toast(REVERT_DEVICE_SUCCESS).await.unwrap();
    ui.check_disappearance("confirm-popup-submit").await.unwrap();
    // Reverting the whole device restores the factory MSID password, so "Take ownership" reappears.
    ui.check_appearance("activity-take-ownership").await.unwrap();
}

pub async fn revert_secondary_sp(ui: &Driver<ui::MainWindow>, ssc: Ssc) {
    // Switch to the "Revert device" activity and revert just the secondary SP.
    select_activity(ui, "activity-revert-device").await;
    ui.single_click("revert-scope", Left).await.unwrap();
    ui.select_combo_box_item("revert-scope", secondary_revert_scope(ssc)).unwrap();
    ui.enter_text("revert-password", str::from_utf8(&NEW_PASSWORD).unwrap()).await.unwrap();
    ui.invoke_when_enabled("revert-submit").await.unwrap();
    // Reverting asks for confirmation in a popup before going ahead.
    ui.invoke_when_enabled("confirm-popup-submit").await.unwrap();
    ui.check_appearance_toast(REVERT_DEVICE_SUCCESS).await.unwrap();
    ui.check_disappearance("confirm-popup-submit").await.unwrap();
    ui.check_disappearance("revert-password").await.unwrap();
    // Reverting the secondary SP deactivates it, so its "Activate" activity reappears.
    ui.check_appearance("activity-activate-secondary-sp").await.unwrap();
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
    ui.invoke_when_enabled("login-submit").await.unwrap();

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
    ui.invoke_when_enabled("logout-submit").await.unwrap();
    ui.check_appearance("login-submit").await.unwrap();
}

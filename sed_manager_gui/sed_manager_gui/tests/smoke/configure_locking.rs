//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io::Write as _;

use rstest::rstest;
#[cfg(target_os = "linux")]
use sed_manager_gui::application::locking_session_commands::WRITE_MBR_CANCELLED;
use sed_manager_gui::application::locking_session_commands::{
    CHANGE_LOCKING_PASSWORD_SUCCESS, COMMIT_AUTHORITIES_FAIL, COMMIT_AUTHORITIES_SUCCESS, COMMIT_LOCKING_RANGES_FAIL,
    COMMIT_LOCKING_RANGES_SUCCESS, COMMIT_MBR_CONTROL_SUCCESS, ERASE_LOCKING_RANGE_SUCCESS, WRITE_MBR_SUCCESS,
};
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{
    TEST_PASSWORD, USER1_PASSWORD, activate_locking, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn set_locking_range_parameters(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        set_locking_range_parameters_(
            ui,
            1,
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            Some("1001"),
            Some("2003"),
        )
        .await;

        commit_locking_ranges(ui, true).await;

        ui.check_condition("save-ranges-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();

        check_locking_range_parameters(
            ui,
            1,
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            Some("500 KiB"),
            Some("1000 KiB"),
        )
        .await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn set_locking_range_parameters_invalid(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        set_locking_range_parameters_(ui, 1, None, None, None, None, Some("200 KiB"), Some("100 KiB")).await;
        commit_locking_ranges(ui, false).await;

        // The commit button should stay enabled.
        ui.check_condition("save-ranges-submit", |element| element.accessible_enabled() == Some(true))
            .await
            .unwrap();

        check_locking_range_parameters(ui, 1, None, None, None, None, Some("200 KiB"), Some("100 KiB")).await;
        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn erase_locking_range(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        // Erase the global range.
        ui.check_enabled("locking-range-erase-0").await.unwrap();
        ui.invoke_default_action("locking-range-erase-0").unwrap();
        ui.check_enabled("confirm-popup-submit").await.unwrap();
        ui.invoke_default_action("confirm-popup-submit").unwrap();
        ui.check_appearance_toast(ERASE_LOCKING_RANGE_SUCCESS).await.unwrap();
        ui.check_disappearance("confirm-popup-submit").await.unwrap();

        logout(ui).await;

        app.close().await;
    });
}

#[test]
fn set_authority_parameters() {
    run_test(|| async {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, Ssc::OpalV2).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        // Switch to the "Authorities" tab.
        ui.single_click_by_label("Authorities", Left).await.unwrap();

        // User1 is disabled by default, and there are no pending changes.
        check_authority_parameters(ui, "User1", Some(""), Some(false)).await;
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        // Discard the changes and see if they were restored.
        set_authority_parameters_(ui, "User1", Some("Discarded"), Some(true)).await;
        discard_authorities(ui).await;
        check_authority_parameters(ui, "User1", Some(""), Some(false)).await;
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        // Change them again, this time for real.
        set_authority_parameters_(ui, "User1", Some("Alice"), Some(true)).await;
        commit_authorities(ui, true).await;

        // Check if the parameters of the authorities are as we set them after they were reloaded.
        ui.check_condition("save-authorities-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();
        ui.check_appearance("logout-submit").await.unwrap();
        check_authority_parameters(ui, "User1", Some("Alice"), Some(true)).await;

        logout(ui).await;

        app.close().await;
    });
}

#[test]
fn change_password() {
    run_test(|| async {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, Ssc::OpalV2).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        // Switch to the "Authorities" tab
        ui.single_click_by_label("Authorities", Left).await.unwrap();

        // Change the password of "Admin1" via the password popup.
        ui.invoke_default_action("authority-change-password-Admin1").unwrap();
        ui.check_appearance("password-popup-submit").await.unwrap();
        ui.enter_text("new-password", USER1_PASSWORD).await.unwrap();
        ui.enter_text("repeat-password", USER1_PASSWORD).await.unwrap();
        ui.check_enabled("password-popup-submit").await.unwrap();
        ui.invoke_default_action("password-popup-submit").unwrap();
        ui.check_appearance_toast(CHANGE_LOCKING_PASSWORD_SUCCESS).await.unwrap();
        ui.check_disappearance("password-popup-submit").await.unwrap();

        logout(ui).await;

        // Select "Admin1" authority for login
        ui.single_click("login-authority", Left).await.unwrap();
        ui.select_combo_box_item("login-authority", "Admin1").unwrap();
        assert_eq!(ui.accessible_value("login-authority").unwrap().as_deref(), Some("Admin1"));

        // Logging in as "Admin1" with the new password confirms that the
        // password change went through.
        ui.enter_text("login-password", USER1_PASSWORD).await.unwrap();
        ui.check_enabled("login-submit").await.unwrap();
        ui.invoke_default_action("login-submit").unwrap();
        ui.check_appearance("logout-submit").await.unwrap();

        logout(ui).await;

        app.close().await;
    });
}

#[test]
fn configure_mbr_control() {
    run_test(|| async {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, Ssc::OpalV2).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        open_mbr_tab(ui).await;
        check_mbr_enabled(ui, false).await;

        // Switch the MBR to enabled. This writes to the device immediately.
        set_mbr_enabled(ui, true).await;

        // The value is reloaded from the device immediately. Wait for the switch to
        // be turned on again.
        check_mbr_enabled(ui, true).await;

        // Log out and back in, so that the MBR status is read from the device
        // in a fresh session.
        logout(ui).await;
        login_admin1(ui).await;
        open_mbr_tab(ui).await;
        check_mbr_enabled(ui, true).await;

        logout(ui).await;

        app.close().await;
    });
}

#[test]
fn upload_mbr() {
    // The image spans multiple of the UI's 1 MiB chunks. Its size is a prime
    // number, so it can't line up with the chunks, or any other power-of-two
    // transfer size, and the last chunk is always a partial one. The contents
    // repeat with a prime period too, so misplaced chunks would corrupt the
    // image.
    let image_len = 2_999_999;
    let image: Vec<u8> = (0..image_len).map(|i: u32| (i % 251) as u8).collect();
    let (image_file, image_path) = write_temp_image(&image);

    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, Ssc::OpalV2).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        open_mbr_tab(ui).await;
        enter_mbr_image_path(ui, &image_path).await;
        assert_eq!(ui.accessible_value("mbr-image-path").unwrap().as_deref(), Some(image_path.as_str()));

        start_mbr_upload(ui).await;
        check_mbr_upload_finished(ui, WRITE_MBR_SUCCESS).await;

        logout(ui).await;

        app.close().await;
    });

    drop(image_file);
}

#[cfg(target_os = "linux")]
#[test]
fn cancel_mbr_upload() {
    let dir = tempfile::tempdir().unwrap();
    let fifo_path = dir.path().join("image.fifo");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo_path,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();
    let fifo_path = fifo_path.to_str().unwrap().to_owned();

    let (image_file, image_path) = write_temp_image(&[0xA5; 4099]);

    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, Ssc::OpalV2).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        open_mbr_tab(ui).await;
        enter_mbr_image_path(ui, &fifo_path).await;

        // Start uploading from the pipe, but don't write anything yet. The
        // button turns into "Cancel" only after the command reports the first
        // progress. The read blocks until the test writes to or closes the pipe,
        // so the upload can't finish while the test cancels it.
        let writer = spawn_fifo_writer(&fifo_path);
        start_mbr_upload(ui).await;
        request_mbr_upload_cancel(ui).await;

        // Writing to the pipe unblocks the read, and the cancel request is
        // picked up before reading the next chunk. The pipe must not be closed
        // before that, or the upload would finish successfully instead.
        writer.send(vec![0x5A; 4099]).unwrap();
        check_mbr_upload_finished(ui, WRITE_MBR_CANCELLED).await;
        drop(writer);

        // Start uploading from the pipe again, but this time, close the pipe
        // after cancelling. The upload finishes successfully, since the cancel
        // request comes too late, when there is nothing more to read.
        let writer = spawn_fifo_writer(&fifo_path);
        start_mbr_upload(ui).await;
        request_mbr_upload_cancel(ui).await;
        drop(writer);
        check_mbr_upload_finished(ui, WRITE_MBR_SUCCESS).await;

        // The late cancel request must not cancel the next upload. Wait for the
        // previous toasts to go away, so that they can't be mistaken for the
        // outcome of the next upload.
        ui.check_disappearance_toast(WRITE_MBR_SUCCESS).await.unwrap();
        ui.check_disappearance_toast(WRITE_MBR_CANCELLED).await.unwrap();
        enter_mbr_image_path(ui, &image_path).await;
        start_mbr_upload(ui).await;
        check_mbr_upload_finished(ui, WRITE_MBR_SUCCESS).await;

        logout(ui).await;

        app.close().await;
    });

    drop(image_file);
}

/// Opens the named pipe for writing on a separate thread, since opening blocks until the
/// other end is opened for reading. The data sent to the returned channel is written to
/// the pipe, and the pipe is closed when the channel is dropped.
#[cfg(target_os = "linux")]
fn spawn_fifo_writer(path: &str) -> std::sync::mpsc::Sender<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let path = path.to_owned();
    std::thread::spawn(move || {
        let mut fifo = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        for data in rx {
            // The reader may have closed the pipe already, which is not an
            // error for the test.
            let _ = fifo.write_all(&data);
        }
    });
    tx
}

/// Writes the data into a new temporary file. The file is deleted when the returned handle is
/// dropped, so it must be kept alive until the test is done with the returned path.
fn write_temp_image(data: &[u8]) -> (tempfile::NamedTempFile, String) {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(data).unwrap();
    file.flush().unwrap();
    let path = file.path().to_str().unwrap().to_owned();
    (file, path)
}

/// Switches to the "Shadow MBR" tab and waits for its controls to become usable.
async fn open_mbr_tab(ui: &Driver<ui::MainWindow>) {
    ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
    ui.check_enabled("mbr-enabled").await.unwrap();
}

async fn check_mbr_enabled(ui: &Driver<ui::MainWindow>, expected: bool) {
    ui.check_enabled("mbr-enabled").await.unwrap();
    assert_eq!(ui.accessible_checked("mbr-enabled").unwrap(), Some(expected));
}

/// Flips the MBR switch if it's not already in the desired state. The change is written to
/// the device immediately, without a separate commit.
async fn set_mbr_enabled(ui: &Driver<ui::MainWindow>, value: bool) {
    ui.check_enabled("mbr-enabled").await.unwrap();
    if ui.accessible_checked("mbr-enabled").unwrap() != Some(value) {
        ui.invoke_default_action("mbr-enabled").unwrap();
        ui.check_appearance_toast(COMMIT_MBR_CONTROL_SUCCESS).await.unwrap();
    }
}

/// Enters the path of the MBR image into the text field. The text field is shown first if the
/// file picker is selected instead, since the OS's file picker can't be driven by the test.
async fn enter_mbr_image_path(ui: &Driver<ui::MainWindow>, path: &str) {
    ui.check_enabled("mbr-toggle-file-picker").await.unwrap();
    // Hidden elements can't be found, so the text field is missing while the file picker is shown.
    if ui.find_unique("mbr-image-path").is_err() {
        ui.invoke_default_action("mbr-toggle-file-picker").unwrap();
        ui.check_appearance("mbr-image-path").await.unwrap();
    }
    ui.enter_text("mbr-image-path", path).await.unwrap();
}

async fn start_mbr_upload(ui: &Driver<ui::MainWindow>) {
    // Same as for the save buttons, the upload is invoked synchronously so
    // that the button can't get disabled by background commands mid-click.
    ui.check_enabled("mbr-upload-submit").await.unwrap();
    ui.invoke_default_action("mbr-upload-submit").unwrap();
}

/// Cancels the ongoing upload once the upload button has turned into "Cancel". It does so only
/// after the upload has reported its first progress.
#[cfg(target_os = "linux")]
async fn request_mbr_upload_cancel(ui: &Driver<ui::MainWindow>) {
    check_mbr_upload_button(ui, "Cancel").await;
    ui.invoke_default_action("mbr-upload-submit").unwrap();
}

/// Waits for the toast reporting the outcome of the upload, and for the button to turn back from
/// "Cancel" to "Upload" and become usable again.
async fn check_mbr_upload_finished(ui: &Driver<ui::MainWindow>, toast: &str) {
    ui.check_appearance_toast(toast).await.unwrap();
    check_mbr_upload_button(ui, "Upload").await;
}

async fn check_mbr_upload_button(ui: &Driver<ui::MainWindow>, label: &str) {
    ui.check_condition("mbr-upload-submit", |element| {
        element.accessible_enabled() == Some(true) && element.accessible_label().as_deref() == Some(label)
    })
    .await
    .unwrap();
}

async fn login_admin1(ui: &Driver<sed_manager_gui_slint::MainWindow>) {
    // Switch to the "Configure locking" activity.
    ui.check_appearance("activity-configure-locking").await.unwrap();
    ui.single_click("activity-configure-locking", Left).await.unwrap();
    ui.check_condition("login-authority", |element| element.accessible_value().is_some_and(|value| !value.is_empty()))
        .await
        .unwrap();

    // Log in as "Admin1".
    ui.enter_text("login-password", TEST_PASSWORD).await.unwrap();
    ui.check_enabled("login-submit").await.unwrap();
    ui.invoke_default_action("login-submit").unwrap();

    // The logout button appears when login is successful.
    ui.check_appearance("logout-submit").await.unwrap();
}

async fn logout(ui: &Driver<sed_manager_gui_slint::MainWindow>) {
    // Log back out and wait for the login panel to reappear.
    ui.invoke_default_action("logout-submit").unwrap();
    ui.check_appearance("login-submit").await.unwrap();
}

async fn commit_locking_ranges(ui: &Driver<ui::MainWindow>, expect_success: bool) {
    ui.check_enabled("save-ranges-submit").await.unwrap();
    ui.invoke_default_action("save-ranges-submit").unwrap();
    if expect_success {
        ui.check_appearance_toast(COMMIT_LOCKING_RANGES_SUCCESS).await.unwrap();
    } else {
        ui.check_appearance_toast(COMMIT_LOCKING_RANGES_FAIL).await.unwrap();
    }
}

#[expect(clippy::too_many_arguments)]
async fn set_locking_range_parameters_(
    ui: &Driver<ui::MainWindow>,
    range_idx: usize,
    read_lock_enabled: Option<bool>,
    write_lock_enabled: Option<bool>,
    read_locked: Option<bool>,
    write_locked: Option<bool>,
    start: Option<&str>,
    end: Option<&str>,
) {
    ui.check_appearance(&format!("locking-range-read-lock-enabled-{range_idx}")).await.unwrap();
    let checkboxes = [
        read_lock_enabled.map(|value| (format!("locking-range-read-lock-enabled-{range_idx}"), value)),
        write_lock_enabled.map(|value| (format!("locking-range-write-lock-enabled-{range_idx}"), value)),
        read_locked.map(|value| (format!("locking-range-read-locked-{range_idx}"), value)),
        write_locked.map(|value| (format!("locking-range-write-locked-{range_idx}"), value)),
    ];
    for (accessible_id, value) in checkboxes.into_iter().flatten() {
        set_checkbox(ui, &accessible_id, value);
    }

    let textboxes = [
        start.map(|value| (format!("locking-range-start-{range_idx}"), value)),
        end.map(|value| (format!("locking-range-end-{range_idx}"), value)),
    ];
    for (accessible_id, value) in textboxes.into_iter().flatten() {
        ui.enter_text(&accessible_id, value).await.unwrap();
    }
}

#[expect(clippy::too_many_arguments)]
async fn check_locking_range_parameters(
    ui: &Driver<ui::MainWindow>,
    range_idx: usize,
    read_lock_enabled: Option<bool>,
    write_lock_enabled: Option<bool>,
    read_locked: Option<bool>,
    write_locked: Option<bool>,
    start: Option<&str>,
    end: Option<&str>,
) {
    ui.check_appearance(&format!("locking-range-read-lock-enabled-{range_idx}")).await.unwrap();
    let checkboxes = [
        read_lock_enabled.map(|value| (format!("locking-range-read-lock-enabled-{range_idx}"), value)),
        write_lock_enabled.map(|value| (format!("locking-range-write-lock-enabled-{range_idx}"), value)),
        read_locked.map(|value| (format!("locking-range-read-locked-{range_idx}"), value)),
        write_locked.map(|value| (format!("locking-range-write-locked-{range_idx}"), value)),
    ];
    for (accessible_id, value) in checkboxes.into_iter().flatten() {
        assert_eq!(ui.accessible_checked(&accessible_id).unwrap(), Some(value));
    }

    let textboxes = [
        start.map(|value| (format!("locking-range-start-{range_idx}"), value)),
        end.map(|value| (format!("locking-range-end-{range_idx}"), value)),
    ];
    for (accessible_id, value) in textboxes.into_iter().flatten() {
        assert_eq!(ui.accessible_value(&accessible_id).unwrap().as_deref(), Some(value));
    }
}

async fn commit_authorities(ui: &Driver<ui::MainWindow>, expect_success: bool) {
    ui.check_enabled("save-authorities-submit").await.unwrap();
    ui.invoke_default_action("save-authorities-submit").unwrap();
    if expect_success {
        ui.check_appearance_toast(COMMIT_AUTHORITIES_SUCCESS).await.unwrap();
    } else {
        ui.check_appearance_toast(COMMIT_AUTHORITIES_FAIL).await.unwrap();
    }
}

async fn discard_authorities(ui: &Driver<ui::MainWindow>) {
    ui.check_enabled("discard-authorities-submit").await.unwrap();
    ui.invoke_default_action("discard-authorities-submit").unwrap();
}

async fn set_authority_parameters_(
    ui: &Driver<ui::MainWindow>,
    authority: &str,
    common_name: Option<&str>,
    enabled: Option<bool>,
) {
    ui.check_appearance(&format!("authority-enabled-{authority}")).await.unwrap();
    if let Some(value) = enabled {
        set_checkbox(ui, &format!("authority-enabled-{authority}"), value);
    }
    if let Some(value) = common_name {
        ui.enter_text(&format!("authority-common-name-{authority}"), value).await.unwrap();
    }
}

async fn check_authority_parameters(
    ui: &Driver<ui::MainWindow>,
    authority: &str,
    common_name: Option<&str>,
    enabled: Option<bool>,
) {
    ui.check_appearance(&format!("authority-enabled-{authority}")).await.unwrap();
    if let Some(value) = enabled {
        assert_eq!(ui.accessible_checked(&format!("authority-enabled-{authority}")).unwrap(), Some(value));
    }
    if let Some(value) = common_name {
        let accessible_id = format!("authority-common-name-{authority}");
        assert_eq!(ui.accessible_value(&accessible_id).unwrap().as_deref(), Some(value));
    }
}

fn set_checkbox(ui: &Driver<ui::MainWindow>, accessible_id: &str, value: bool) {
    let current_value = ui.accessible_checked(accessible_id).unwrap().unwrap();
    if current_value != value {
        ui.invoke_default_action(accessible_id).unwrap();
    }
}

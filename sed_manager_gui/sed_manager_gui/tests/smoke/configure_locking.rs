//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io::Write as _;
use std::rc::Rc;
use std::time::Duration;

use rstest::rstest;
use sed_async::{LocalRuntimeExt as _, SlintRuntime};
use sed_manager::Host;
use sed_manager_gui::application::create_application;
use sed_manager_gui::application::locking_session_commands::{
    CHANGE_LOCKING_PASSWORD_SUCCESS, COMMIT_AUTHORITIES_SUCCESS, COMMIT_LOCKING_RANGES_FAIL,
    COMMIT_LOCKING_RANGES_SUCCESS, COMMIT_MBR_CONTROL_SUCCESS, ERASE_LOCKING_RANGE_SUCCESS,
};
use sed_manager_gui::command::Command;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use slint::ComponentHandle as _;
use slint::platform::PointerEventButton::Left;
use tracing::Span;

use crate::driver::Driver;
use crate::shared_steps::{
    TEST_PASSWORD, USER1_PASSWORD, activate_locking, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn set_locking_range_parameters(#[case] ssc: Ssc) {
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
        login_admin1(&ui).await;

        // Toggle range locking parameters.
        let locking_param_ids = [
            "locking-range-read-lock-enabled-1",
            "locking-range-write-lock-enabled-1",
            "locking-range-read-locked-1",
            "locking-range-write-locked-1",
        ];
        for checkbox_id in locking_param_ids {
            ui.check_appearance(checkbox_id).await.unwrap();
            assert_eq!(ui.accessible_checked(checkbox_id).unwrap(), Some(false));
            ui.invoke_default_action(checkbox_id).unwrap();
        }

        // Move the range to unaligned LBAs.
        ui.enter_text("locking-range-start-1", "1001").await.unwrap();
        ui.enter_text("locking-range-end-1", "2003").await.unwrap();
        assert_eq!(ui.accessible_value("locking-range-start-1").unwrap().as_deref(), Some("500 KiB"));
        assert_eq!(ui.accessible_value("locking-range-end-1").unwrap().as_deref(), Some("1000 KiB"));

        // Commit the locking ranges. Click the button synchronously to avoid it being accidentally
        // disable due to a background action.
        ui.check_enabled("save-ranges-submit").await.unwrap();
        ui.invoke_default_action("save-ranges-submit").unwrap();
        ui.check_appearance_toast(COMMIT_LOCKING_RANGES_SUCCESS).await.unwrap();

        // Assert that commit button is disabled after commit, data should be up to date.
        ui.check_condition("save-ranges-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();

        // Check if the freshly reloaded values match what we supplied.
        // We must wait for the elements to appear as they are fully reloaded.
        ui.check_appearance(locking_param_ids[0]).await.unwrap();
        for checkbox_id in locking_param_ids {
            assert_eq!(ui.accessible_checked(checkbox_id).unwrap(), Some(true));
        }
        assert_eq!(ui.accessible_value("locking-range-start-1").unwrap().as_deref(), Some("500 KiB"));
        assert_eq!(ui.accessible_value("locking-range-end-1").unwrap().as_deref(), Some("1000 KiB"));

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn set_locking_range_parameters_invalid(#[case] ssc: Ssc) {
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
        login_admin1(&ui).await;

        // Move the range to unaligned LBAs.
        ui.check_appearance("locking-range-start-1").await.unwrap();
        ui.enter_text("locking-range-start-1", "200 KiB").await.unwrap();
        ui.enter_text("locking-range-end-1", "100 KiB").await.unwrap();

        // Commit the locking ranges. Click the button synchronously to avoid it being accidentally
        // disable due to a background action.
        ui.check_enabled("save-ranges-submit").await.unwrap();
        ui.invoke_default_action("save-ranges-submit").unwrap();
        ui.check_appearance_toast(COMMIT_LOCKING_RANGES_FAIL).await.unwrap();

        // The commit button should stay enabled.
        ui.check_condition("save-ranges-submit", |element| element.accessible_enabled() == Some(true))
            .await
            .unwrap();

        // Make sure the values the user typed remain.
        ui.check_appearance("locking-range-start-1").await.unwrap();
        assert_eq!(ui.accessible_value("locking-range-start-1").unwrap().as_deref(), Some("200 KiB"));
        assert_eq!(ui.accessible_value("locking-range-end-1").unwrap().as_deref(), Some("100 KiB"));

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn erase_locking_range(#[case] ssc: Ssc) {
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
        login_admin1(&ui).await;

        // Erase the global range.
        ui.check_enabled("locking-range-erase-0").await.unwrap();
        ui.invoke_default_action("locking-range-erase-0").unwrap();
        ui.check_enabled("confirm-popup-submit").await.unwrap();
        ui.invoke_default_action("confirm-popup-submit").unwrap();
        ui.check_appearance_toast(ERASE_LOCKING_RANGE_SUCCESS).await.unwrap();
        ui.check_disappearance("confirm-popup-submit").await.unwrap();

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[test]
fn set_authority_parameters() {
    run_test(|| async {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, Ssc::OpalV2).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        login_admin1(&ui).await;

        // Switch to the "Authorities" tab.
        ui.single_click_by_label("Authorities", Left).await.unwrap();

        // Enable User1, which is disabled by default.
        let checkbox_id = "authority-enabled-User1";
        ui.check_appearance(checkbox_id).await.unwrap();
        assert_eq!(ui.accessible_checked(checkbox_id).unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        // Discard the changes and see if they were restored.
        ui.invoke_default_action(checkbox_id).unwrap();
        ui.check_enabled("discard-authorities-submit").await.unwrap();
        ui.invoke_default_action("discard-authorities-submit").unwrap();
        ui.check_appearance(checkbox_id).await.unwrap();
        assert_eq!(ui.accessible_checked(checkbox_id).unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        // Change it again, this time for real.
        ui.invoke_default_action(checkbox_id).unwrap();

        // Commit the authorities.
        ui.check_enabled("save-authorities-submit").await.unwrap();
        ui.invoke_default_action("save-authorities-submit").unwrap();
        ui.check_appearance_toast(COMMIT_AUTHORITIES_SUCCESS).await.unwrap();

        // Check if the parameters of the authorities are as we set it after they were reloaded.
        ui.check_condition("save-authorities-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();
        ui.check_appearance("logout-submit").await.unwrap();
        ui.check_appearance(checkbox_id).await.unwrap();
        assert_eq!(ui.accessible_checked(checkbox_id).unwrap(), Some(true));

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[test]
fn change_password() {
    run_test(|| async {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, Ssc::OpalV2).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        login_admin1(&ui).await;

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

        logout(&ui).await;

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

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
    });
}

#[test]
fn configure_mbr_control() {
    run_test(|| async {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, Ssc::OpalV2).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        login_admin1(&ui).await;

        // Switch to the "Shadow MBR" tab and wait for controls to appear.
        ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
        let switch_id = "mbr-enabled";
        ui.check_enabled(switch_id).await.unwrap();
        assert_eq!(ui.accessible_checked(switch_id).unwrap(), Some(false));

        // Switch the MBR to enabled. This writes to the device immediately.
        ui.invoke_default_action(switch_id).unwrap();
        ui.check_appearance_toast(COMMIT_MBR_CONTROL_SUCCESS).await.unwrap();

        // The value is reloaded from the device immediately. Wait for the switch to
        // be turned on again.
        ui.check_enabled(switch_id).await.unwrap();
        assert_eq!(ui.accessible_checked(switch_id).unwrap(), Some(true));

        // Log out and back in, so that the MBR status is read from the device
        // in a fresh session.
        logout(&ui).await;
        login_admin1(&ui).await;
        ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
        ui.check_enabled(switch_id).await.unwrap();
        assert_eq!(ui.accessible_checked(switch_id).unwrap(), Some(true));

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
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
    let mut image_file = tempfile::NamedTempFile::new().unwrap();
    image_file.write_all(&image).unwrap();
    image_file.flush().unwrap();
    let image_path = image_file.path().to_str().unwrap().to_owned();

    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, Ssc::OpalV2).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        login_admin1(&ui).await;

        // Switch to the "Shadow MBR" tab, and switch from the file picker to
        // the text field. The OS's file picker can't be driven by the test.
        ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
        ui.check_enabled("mbr-toggle-file-picker").await.unwrap();
        ui.invoke_default_action("mbr-toggle-file-picker").unwrap();
        ui.enter_text("mbr-image-path", &image_path).await.unwrap();
        assert_eq!(ui.accessible_value("mbr-image-path").unwrap().as_deref(), Some(image_path.as_str()));

        // Same as for the save buttons, the upload is invoked synchronously so
        // that the button can't get disabled by background commands mid-click.
        ui.check_enabled("mbr-upload-submit").await.unwrap();
        ui.invoke_default_action("mbr-upload-submit").unwrap();
        ui.check_appearance_toast("MBR image written").await.unwrap();

        // Once the upload is finished, the button turns back from "Cancel" to
        // "Upload", and becomes usable again.
        ui.check_enabled("mbr-upload-submit").await.unwrap();
        ui.check_condition("mbr-upload-submit", |element| element.accessible_label().as_deref() == Some("Upload"))
            .await
            .unwrap();

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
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

    let mut image_file = tempfile::NamedTempFile::new().unwrap();
    image_file.write_all(&[0xA5; 4099]).unwrap();
    image_file.flush().unwrap();
    let image_path = image_file.path().to_str().unwrap().to_owned();

    run_test(move || async move {
        let runtime = Rc::new(SlintRuntime);
        let ui = ui::MainWindow::new().unwrap();
        let (command_loop, update_loop, command_tx) = create_application(Host::new(), ui.clone_strong());
        let command_task = runtime.spawn_local(command_loop.run(runtime.clone()));
        runtime.spawn_local(update_loop.run());

        let ui = Driver::new(ui, Duration::from_secs(5));

        scan_devices(&ui).await;
        select_virtual_device(&ui, Ssc::OpalV2).await;
        take_ownership(&ui).await;
        activate_locking(&ui).await;
        login_admin1(&ui).await;

        ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
        ui.check_enabled("mbr-toggle-file-picker").await.unwrap();
        ui.invoke_default_action("mbr-toggle-file-picker").unwrap();
        ui.enter_text("mbr-image-path", &fifo_path).await.unwrap();

        // Start uploading from the pipe, but don't write anything yet. The
        // button turns into "Cancel" only after the command reports the first
        // progress. The read blocks until the test writes to or closes the pipe,
        // so the upload can't finish while the test cancels it.
        let writer = spawn_fifo_writer(&fifo_path);
        ui.check_enabled("mbr-upload-submit").await.unwrap();
        ui.invoke_default_action("mbr-upload-submit").unwrap();
        check_mbr_upload_button(&ui, "Cancel").await;
        ui.invoke_default_action("mbr-upload-submit").unwrap();

        // Writing to the pipe unblocks the read, and the cancel request is
        // picked up before reading the next chunk. The pipe must not be closed
        // before that, or the upload would finish successfully instead.
        writer.send(vec![0x5A; 4099]).unwrap();
        ui.check_appearance_toast("Cancelled writing MBR image").await.unwrap();
        check_mbr_upload_button(&ui, "Upload").await;
        drop(writer);

        // Start uploading from the pipe again, but this time, close the pipe
        // after cancelling. The upload finishes successfully, since the cancel
        // request comes too late, when there is nothing more to read.
        let writer = spawn_fifo_writer(&fifo_path);
        ui.check_enabled("mbr-upload-submit").await.unwrap();
        ui.invoke_default_action("mbr-upload-submit").unwrap();
        check_mbr_upload_button(&ui, "Cancel").await;
        ui.invoke_default_action("mbr-upload-submit").unwrap();
        drop(writer);
        ui.check_appearance_toast("MBR image written").await.unwrap();
        check_mbr_upload_button(&ui, "Upload").await;

        // The late cancel request must not cancel the next upload. Wait for the
        // previous toasts to go away, so that they can't be mistaken for the
        // outcome of the next upload.
        ui.check_disappearance_toast("MBR image written").await.unwrap();
        ui.check_disappearance_toast("Cancelled writing MBR image").await.unwrap();
        ui.enter_text("mbr-image-path", &image_path).await.unwrap();
        ui.check_enabled("mbr-upload-submit").await.unwrap();
        ui.invoke_default_action("mbr-upload-submit").unwrap();
        ui.check_appearance_toast("MBR image written").await.unwrap();
        check_mbr_upload_button(&ui, "Upload").await;

        logout(&ui).await;

        command_tx.send((Span::none(), Command::Close)).await.unwrap();
        command_task.await.unwrap();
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

#[cfg(target_os = "linux")]
async fn check_mbr_upload_button(ui: &Driver<sed_manager_gui_slint::MainWindow>, label: &str) {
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

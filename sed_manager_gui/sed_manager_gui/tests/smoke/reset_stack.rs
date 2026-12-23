//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::tper_commands::RESET_STACK_SUCCESS;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_locking, login_admin1, logout, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn reset_stack(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        reset_stack_(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn reset_stack_while_logged_in(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        login_admin1(ui).await;

        // Wait for the locking SP's tables to load. The MBR status is loaded
        // right after the locking ranges in the same queue, so the session can
        // only become idle after everything is loaded once the ranges have
        // shown up.
        ui.check_appearance("locking-range-read-lock-enabled-0").await.unwrap();
        ui.check_enabled("logout-submit").await.unwrap();

        // The stack reset aborts the locking session, which takes the user
        // back to the login panel.
        reset_stack_(ui).await;
        ui.check_appearance("login-submit").await.unwrap();
        ui.check_disappearance("logout-submit").await.unwrap();

        // Logging in again works as usual.
        login_admin1(ui).await;
        logout(ui).await;

        app.close().await;
    });
}

async fn reset_stack_(ui: &Driver<ui::MainWindow>) {
    ui.check_enabled("activity-reset-stack").await.unwrap();
    ui.invoke_default_action("activity-reset-stack").unwrap();
    ui.check_appearance_toast(RESET_STACK_SUCCESS).await.unwrap();
}

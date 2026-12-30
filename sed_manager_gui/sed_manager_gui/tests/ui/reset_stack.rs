//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::tper_commands::RESET_STACK_SUCCESS;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::credentials::*;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_secondary_sp_if_supported, login_as, logout, range_authority, scan_devices, select_virtual_device,
    take_ownership,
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
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn reset_stack_while_logged_in(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // The stack reset aborts the locking session, which takes the user
        // back to the login panel. The reset is deliberately not waiting for the
        // locking SP's tables to load, so the loading is likely interrupted.
        // The failed loads must not clear the authorities needed to log in.
        reset_stack_(ui).await;
        ui.check_appearance("login-submit").await.unwrap();
        ui.check_disappearance("logout-submit").await.unwrap();

        // Logging in again works as usual.
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        logout(ui).await;

        app.close().await;
    });
}

async fn reset_stack_(ui: &Driver<ui::MainWindow>) {
    ui.invoke_when_enabled("activity-reset-stack").await.unwrap();
    ui.check_appearance_toast(RESET_STACK_SUCCESS).await.unwrap();
}

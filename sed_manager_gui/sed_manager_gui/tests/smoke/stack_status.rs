//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::tper_commands::GET_STACK_STATE_SUCCESS;
use sed_spec::ssc::Ssc;

use crate::shared_steps::{scan_devices, select_virtual_device};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn query_stack_status(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;

        ui.check_appearance("activity-stack-status").await.unwrap();
        ui.invoke_default_action("activity-stack-status").unwrap();
        ui.check_enabled("stack-status-refresh").await.unwrap();
        ui.invoke_default_action("stack-status-refresh").unwrap();
        ui.check_appearance_toast(GET_STACK_STATE_SUCCESS).await.unwrap();

        app.close().await;
    });
}

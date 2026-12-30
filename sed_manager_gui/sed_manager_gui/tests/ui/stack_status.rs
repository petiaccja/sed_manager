//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui::application::tper_commands::GET_STACK_STATE_SUCCESS;
use sed_spec::ssc::Ssc;

use crate::shared_steps::{scan_devices, select_activity, select_virtual_device};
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
fn query_stack_status(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;

        select_activity(ui, "activity-stack-state").await;
        ui.invoke_when_enabled("stack-state-refresh").await.unwrap();
        ui.check_appearance_toast(GET_STACK_STATE_SUCCESS).await.unwrap();

        app.close().await;
    });
}

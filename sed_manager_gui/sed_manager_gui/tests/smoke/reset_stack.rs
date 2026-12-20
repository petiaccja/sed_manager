//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;

use crate::driver::Driver;
use crate::shared_steps::{scan_devices, select_virtual_device};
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

async fn reset_stack_(ui: &Driver<ui::MainWindow>) {
    ui.check_enabled("activity-reset-stack").await.unwrap();
    ui.invoke_default_action("activity-reset-stack").unwrap();
    ui.check_appearance_toast("Stack has been reset").await.unwrap();
}

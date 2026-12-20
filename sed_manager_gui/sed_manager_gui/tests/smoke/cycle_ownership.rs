//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use rstest::rstest;
use sed_spec::ssc::Ssc;

use crate::shared_steps::{
    activate_locking, revert_admin_sp, revert_locking_sp, scan_devices, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

#[rstest]
#[case::opal_2(Ssc::OpalV2)]
fn cycle_ownership_opal_family(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_locking(ui).await;
        revert_locking_sp(ui).await;
        revert_admin_sp(ui).await;

        app.close().await;
    });
}

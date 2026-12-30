//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io::Write as _;

use rstest::rstest;
#[cfg(target_os = "linux")]
use sed_manager_gui::application::locking_session_commands::WRITE_MBR_CANCELLED;
use sed_manager_gui::application::locking_session_commands::{
    CHANGE_LOCKING_PASSWORD_FAIL, CHANGE_LOCKING_PASSWORD_SUCCESS, COMMIT_AUTHORITIES_FAIL, COMMIT_AUTHORITIES_SUCCESS,
    COMMIT_LOCKING_RANGES_FAIL, COMMIT_LOCKING_RANGES_SUCCESS, COMMIT_MBR_CONTROL_SUCCESS, ERASE_LOCKING_RANGE_SUCCESS,
    WRITE_MBR_FAIL, WRITE_MBR_SUCCESS,
};
use sed_manager_gui::application::setup_session_commands::list_secondary_sp_authorities_success;
use sed_manager_gui_slint as ui;
use sed_spec::ssc::Ssc;
use sed_virtual_device::credentials::*;
use slint::platform::PointerEventButton::Left;

use crate::driver::Driver;
use crate::shared_steps::{
    activate_secondary_sp_if_supported, erase_authority, login_as, logout, range_authority, scan_devices,
    select_activity, select_virtual_device, take_ownership,
};
use crate::test_application::TestApplication;
use crate::test_utils::run_test;

/// The size of the shadow MBR table in the preconfigurations of the virtual device.
const MBR_SIZE: u64 = 128 * 1024 * 1024;

/// The start and length displayed for LBAs 1001 and 1002 if the device has an alignment requirement
/// of 8 LBAs.
const ALIGNED_SPAN: (&str, &str) = ("500 KiB", "500 KiB");

/// The start and length displayed for LBAs 1001 and 1002 if the device doesn't report alignment
/// requirements.
const UNALIGNED_SPAN: (&str, &str) = ("500.5 KiB", "501 KiB");

//------------------------------------------------------------------------------
// Login
//------------------------------------------------------------------------------

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn login_wrong_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;

        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&WRONG_PASSWORD).unwrap(), false).await;

        // The failed attempt must not prevent logging in with the right password.
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        logout(ui).await;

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
fn refresh_login_authorities(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;

        // The toast only appears for the refresh, not for the initial loading of the authorities.
        select_activity(ui, "activity-configure-locking").await;
        ui.invoke_when_enabled("login-refresh").await.unwrap();
        ui.check_appearance_toast(&list_secondary_sp_authorities_success(Some(ssc))).await.unwrap();

        // The refreshed authorities can be used to log in.
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        logout(ui).await;

        app.close().await;
    });
}

//------------------------------------------------------------------------------
// Locking ranges
//------------------------------------------------------------------------------

#[rstest]
#[case::enterprise(Ssc::Enterprise, 1, None, Some(UNALIGNED_SPAN))]
#[case::opal_1(Ssc::OpalV1, 1, None, Some(UNALIGNED_SPAN))]
#[case::opal_2(Ssc::OpalV2, 1, Some(COMMON_NAME_ALICE_RANGE), Some(ALIGNED_SPAN))]
#[case::opalite(Ssc::Opalite, 0, None, None)]
#[case::pyrite_1(Ssc::PyriteV1, 0, None, None)]
#[case::pyrite_2(Ssc::PyriteV2, 0, None, None)]
#[case::ruby(Ssc::Ruby, 1, Some(COMMON_NAME_ALICE_RANGE), Some(ALIGNED_SPAN))]
fn set_locking_range_parameters(
    #[case] ssc: Ssc,
    #[case] range_idx: usize,
    #[case] common_name: Option<&'static str>,
    #[case] expected_span: Option<(&'static str, &'static str)>,
) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, range_idx), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        set_locking_range_parameters_(
            ui,
            range_idx,
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            common_name,
            expected_span.map(|_| "1001"),
            expected_span.map(|_| "1002"),
        )
        .await;

        commit_locking_ranges(ui, true).await;

        check_locking_range_parameters(
            ui,
            range_idx,
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            common_name,
            expected_span.map(|(start, _)| start),
            expected_span.map(|(_, length)| length),
        )
        .await;

        // Log out and back in, so that the locking ranges are read from the
        // device in a fresh session.
        logout(ui).await;
        login_as(ui, &range_authority(ssc, range_idx), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        check_locking_range_parameters(
            ui,
            range_idx,
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            common_name,
            expected_span.map(|(start, _)| start),
            expected_span.map(|(_, length)| length),
        )
        .await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::ruby(Ssc::Ruby)]
fn overlapping_locking_ranges(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 1), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // The ranges are [1000, 2000) and [1536, 2560) in LBAs.
        set_locking_range_parameters_(ui, 1, None, None, None, None, None, Some("1000"), Some("1000")).await;
        set_locking_range_parameters_(ui, 2, None, None, None, None, None, Some("1536"), Some("1024")).await;
        commit_locking_ranges(ui, false).await;

        // The user's edits are kept so that they can be corrected, so the
        // commit button should stay enabled.
        ui.check_condition("save-locking-ranges-submit", |element| element.accessible_enabled() == Some(true))
            .await
            .unwrap();

        check_locking_range_parameters(ui, 1, None, None, None, None, None, Some("500 KiB"), Some("500 KiB")).await;
        check_locking_range_parameters(ui, 2, None, None, None, None, None, Some("768 KiB"), Some("512 KiB")).await;
        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::ruby(Ssc::Ruby)]
fn locking_range_beyond_capacity(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 1), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // The virtual device has 4 TiB of capacity, so the end is clamped to
        // that as soon as it's entered.
        set_locking_range_parameters_(ui, 1, None, None, None, None, None, Some("1 TiB"), Some("100 TiB")).await;
        check_locking_range_parameters(ui, 1, None, None, None, None, None, Some("1 TiB"), Some("3 TiB")).await;

        commit_locking_ranges(ui, true).await;

        // Log out and back in, so that the locking ranges are read from the
        // device in a fresh session.
        logout(ui).await;
        login_as(ui, &range_authority(ssc, 1), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        check_locking_range_parameters(ui, 1, None, None, None, None, None, Some("1 TiB"), Some("3 TiB")).await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::ruby(Ssc::Ruby)]
fn set_locking_range_start_caps_length(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 1), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        set_locking_range_parameters_(ui, 1, None, None, None, None, None, Some("1 TiB"), Some("3 TiB")).await;
        set_locking_range_parameters_(ui, 1, None, None, None, None, None, Some("2 TiB"), None).await;
        ui.check_condition("locking-range-length-1", |element| element.accessible_value().as_deref() == Some("2 TiB"))
            .await
            .unwrap();

        logout(ui).await;
        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::ruby(Ssc::Ruby)]
fn erase_locking_range(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, erase_authority(ssc), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Erase the global range.
        erase_locking_range_(ui, 0).await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::ruby(Ssc::Ruby)]
fn erase_non_global_range(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 1), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        set_locking_range_parameters_(ui, 1, None, None, None, None, None, Some("1000"), Some("2000")).await;
        commit_locking_ranges(ui, true).await;

        // On Enterprise, the band master can configure the band, but only the erase master can erase it.
        if range_authority(ssc, 1) != erase_authority(ssc) {
            logout(ui).await;
            login_as(ui, erase_authority(ssc), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        }
        erase_locking_range_(ui, 1).await;

        logout(ui).await;

        app.close().await;
    });
}

//------------------------------------------------------------------------------
// Authorities
//------------------------------------------------------------------------------

#[rstest]
#[case::opal_1(Ssc::OpalV1, None)]
#[case::opal_2(Ssc::OpalV2, Some(COMMON_NAME_ALICE))]
#[case::opalite(Ssc::Opalite, None)]
#[case::pyrite_1(Ssc::PyriteV1, None)]
#[case::pyrite_2(Ssc::PyriteV2, None)]
#[case::ruby(Ssc::Ruby, Some(COMMON_NAME_ALICE))]
fn set_authority_parameters(#[case] ssc: Ssc, #[case] common_name: Option<&'static str>) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Switch to the "Authorities" tab.
        open_authorities_tab(ui).await;

        // User1 is disabled by default, and there are no pending changes.
        check_authority_parameters(ui, "User1", common_name.map(|_| ""), Some(false)).await;
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));

        set_authority_parameters_(ui, "User1", common_name, Some(true)).await;
        commit_authorities(ui, true).await;

        // Check if the parameters of the authorities are as we set them after they were reloaded.
        check_authority_parameters(ui, "User1", common_name, Some(true)).await;

        // Log out and back in, so that the authorities are read from the
        // device in a fresh session.
        logout(ui).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        open_authorities_tab(ui).await;
        check_authority_parameters(ui, "User1", common_name, Some(true)).await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1, None)]
#[case::opal_2(Ssc::OpalV2, Some("Discarded"))]
#[case::opalite(Ssc::Opalite, Some("Discarded"))]
#[case::pyrite_1(Ssc::PyriteV1, Some("Discarded"))]
#[case::pyrite_2(Ssc::PyriteV2, Some("Discarded"))]
#[case::ruby(Ssc::Ruby, Some("Discarded"))]
fn discard_authority_parameters(#[case] ssc: Ssc, #[case] common_name: Option<&'static str>) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Switch to the "Authorities" tab.
        open_authorities_tab(ui).await;

        // User1 is disabled by default, and there are no pending changes.
        check_authority_parameters(ui, "User1", common_name.map(|_| ""), Some(false)).await;
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        // Edits to disabled fields are ignored, so make sure there is something to discard.
        set_authority_parameters_(ui, "User1", common_name, Some(true)).await;
        check_authority_parameters(ui, "User1", common_name, Some(true)).await;

        // Discard the changes and see if they were restored.
        discard_authorities(ui).await;
        check_authority_parameters(ui, "User1", common_name.map(|_| ""), Some(false)).await;
        assert_eq!(ui.accessible_enabled("save-authorities-submit").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("discard-authorities-submit").unwrap(), Some(false));

        logout(ui).await;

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
fn change_password(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Switch to the "Authorities" tab
        open_authorities_tab(ui).await;
        change_authority_password(ui, &range_authority(ssc, 0), str::from_utf8(&SECOND_PASSWORD).unwrap(), true).await;

        logout(ui).await;

        // Logging in as the same authority with the new password confirms that the
        // password change went through.
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&SECOND_PASSWORD).unwrap(), true).await;
        logout(ui).await;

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
fn change_password_too_long(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Switch to the "Authorities" tab
        open_authorities_tab(ui).await;
        change_authority_password(ui, &range_authority(ssc, 0), TOO_LONG_PASSWORD, false).await;

        logout(ui).await;

        // The password must not have changed.
        login_as(ui, &range_authority(ssc, 0), str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn login_as_user1(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Enable "User1" and give it a password.
        open_authorities_tab(ui).await;
        set_authority_parameters_(ui, "User1", None, Some(true)).await;
        commit_authorities(ui, true).await;
        change_authority_password(ui, "User1", str::from_utf8(&SECOND_PASSWORD).unwrap(), true).await;

        logout(ui).await;

        login_as(ui, "User1", str::from_utf8(&SECOND_PASSWORD).unwrap(), true).await;
        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn uncommitted_authority_not_in_login(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // Enable "User1", but don't commit it.
        open_authorities_tab(ui).await;
        set_authority_parameters_(ui, "User1", None, Some(true)).await;
        logout(ui).await;

        // The login authorities reflect the device, so "User1" is not offered.
        // The dropdown is closed again by selecting "Admin1".
        ui.single_click("login-authority", Left).await.unwrap();
        ui.check_appearance_by_label("Admin1").await.unwrap();
        assert!(ui.find_unique_by_label("User1").is_err());
        ui.select_combo_box_item("login-authority", "Admin1").unwrap();

        app.close().await;
    });
}

//------------------------------------------------------------------------------
// Shadow MBR
//------------------------------------------------------------------------------

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn configure_mbr_control(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        open_mbr_tab(ui).await;
        check_mbr_switch(ui, "mbr-enabled", false).await;
        check_mbr_switch(ui, "mbr-done", false).await;

        // Flip the switches one by one. Each of them writes to the device
        // immediately, and the values are reloaded from the device right after.
        set_mbr_switch(ui, "mbr-enabled", true).await;
        check_mbr_switch(ui, "mbr-enabled", true).await;
        check_mbr_switch(ui, "mbr-done", false).await;

        set_mbr_switch(ui, "mbr-done", true).await;
        check_mbr_switch(ui, "mbr-enabled", true).await;
        check_mbr_switch(ui, "mbr-done", true).await;

        // Log out and back in, so that the MBR status is read from the device
        // in a fresh session.
        logout(ui).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;
        open_mbr_tab(ui).await;
        check_mbr_switch(ui, "mbr-enabled", true).await;
        check_mbr_switch(ui, "mbr-done", true).await;

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::enterprise(Ssc::Enterprise)]
fn mbr_not_supported(#[case] ssc: Ssc) {
    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "BandMaster0", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        // The MBR status is loaded right after the locking ranges in the same
        // queue, so the session can only become idle after the MBR status is
        // loaded once the ranges have shown up.
        ui.check_appearance("locking-range-read-lock-enabled-0").await.unwrap();
        ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
        ui.check_enabled("logout-submit").await.unwrap();

        // The controls stay disabled, and it's not treated as an error.
        ui.find_unique_by_label("Not supported").unwrap();
        assert_eq!(ui.accessible_enabled("mbr-enabled").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("mbr-done").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("mbr-toggle-file-picker").unwrap(), Some(false));
        assert_eq!(ui.accessible_enabled("mbr-upload-submit").unwrap(), Some(false));

        logout(ui).await;

        app.close().await;
    });
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn upload_mbr(#[case] ssc: Ssc) {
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
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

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

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn upload_mbr_empty_image(#[case] ssc: Ssc) {
    let (image_file, image_path) = write_temp_image(&[]);

    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        open_mbr_tab(ui).await;
        enter_mbr_image_path(ui, &image_path).await;
        start_mbr_upload(ui).await;
        check_mbr_upload_finished(ui, WRITE_MBR_SUCCESS).await;

        logout(ui).await;

        app.close().await;
    });

    drop(image_file);
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn upload_mbr_missing_file(#[case] ssc: Ssc) {
    let dir = tempfile::Builder::new().prefix(FILE_PATH_MARKER).tempdir().unwrap();
    let image_path = dir.path().join(format!("{FILE_PATH_MARKER}_missing.img")).to_str().unwrap().to_owned();

    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        open_mbr_tab(ui).await;
        enter_mbr_image_path(ui, &image_path).await;
        start_mbr_upload(ui).await;
        check_mbr_upload_finished(ui, WRITE_MBR_FAIL).await;

        logout(ui).await;

        app.close().await;
    });

    drop(dir);
}

#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn upload_mbr_too_big(#[case] ssc: Ssc) {
    // The file is sparse, so it takes no space on the disk. The size is checked
    // before reading anything from the file.
    let image_file = tempfile::Builder::new().prefix(FILE_PATH_MARKER).tempfile().unwrap();
    image_file.as_file().set_len(MBR_SIZE + 1).unwrap();
    let image_path = image_file.path().to_str().unwrap().to_owned();

    run_test(move || async move {
        let app = TestApplication::new();
        let ui = app.driver();

        scan_devices(ui).await;
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

        open_mbr_tab(ui).await;
        enter_mbr_image_path(ui, &image_path).await;
        start_mbr_upload(ui).await;
        check_mbr_upload_finished(ui, WRITE_MBR_FAIL).await;

        logout(ui).await;

        app.close().await;
    });

    drop(image_file);
}

#[cfg(target_os = "linux")]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
fn cancel_mbr_upload(#[case] ssc: Ssc) {
    let dir = tempfile::Builder::new().prefix(FILE_PATH_MARKER).tempdir().unwrap();
    let fifo_path = dir.path().join(format!("{FILE_PATH_MARKER}_image.fifo"));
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
        select_virtual_device(ui, ssc).await;
        take_ownership(ui).await;
        activate_secondary_sp_if_supported(ui, ssc).await;
        login_as(ui, "Admin1", str::from_utf8(&NEW_PASSWORD).unwrap(), true).await;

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

//------------------------------------------------------------------------------
// Helpers
//------------------------------------------------------------------------------

async fn commit_locking_ranges(ui: &Driver<ui::MainWindow>, expect_success: bool) {
    ui.invoke_when_enabled("save-locking-ranges-submit").await.unwrap();
    if expect_success {
        ui.check_appearance_toast(COMMIT_LOCKING_RANGES_SUCCESS).await.unwrap();
        // The save button gets disabled once the ranges are reloaded from the device.
        ui.check_condition("save-locking-ranges-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();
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
    common_name: Option<&str>,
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
        common_name.map(|value| (format!("locking-range-common-name-{range_idx}"), value)),
        start.map(|value| (format!("locking-range-start-{range_idx}"), value)),
        end.map(|value| (format!("locking-range-length-{range_idx}"), value)),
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
    common_name: Option<&str>,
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
        assert_eq!(ui.accessible_checked(&accessible_id).unwrap(), Some(value), "{accessible_id}");
    }

    let textboxes = [
        common_name.map(|value| (format!("locking-range-common-name-{range_idx}"), value)),
        start.map(|value| (format!("locking-range-start-{range_idx}"), value)),
        end.map(|value| (format!("locking-range-length-{range_idx}"), value)),
    ];
    for (accessible_id, value) in textboxes.into_iter().flatten() {
        assert_eq!(ui.accessible_value(&accessible_id).unwrap().as_deref(), Some(value), "{accessible_id}");
    }
}

/// Erases the locking range after confirming it in the popup.
async fn erase_locking_range_(ui: &Driver<ui::MainWindow>, range_idx: usize) {
    let accessible_id = format!("locking-range-erase-{range_idx}");
    ui.invoke_when_enabled(&accessible_id).await.unwrap();
    ui.invoke_when_enabled("confirm-popup-submit").await.unwrap();
    ui.check_appearance_toast(ERASE_LOCKING_RANGE_SUCCESS).await.unwrap();
    ui.check_disappearance("confirm-popup-submit").await.unwrap();
}

async fn commit_authorities(ui: &Driver<ui::MainWindow>, expect_success: bool) {
    ui.invoke_when_enabled("save-authorities-submit").await.unwrap();
    if expect_success {
        ui.check_appearance_toast(COMMIT_AUTHORITIES_SUCCESS).await.unwrap();
        // The save button gets disabled once the authorities are reloaded from the device.
        ui.check_condition("save-authorities-submit", |element| element.accessible_enabled() == Some(false))
            .await
            .unwrap();
    } else {
        ui.check_appearance_toast(COMMIT_AUTHORITIES_FAIL).await.unwrap();
    }
}

async fn discard_authorities(ui: &Driver<ui::MainWindow>) {
    ui.invoke_when_enabled("discard-authorities-submit").await.unwrap();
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

/// Changes the password of the authority via the password popup on the "Authorities" tab.
async fn change_authority_password(ui: &Driver<ui::MainWindow>, authority: &str, password: &str, expect_success: bool) {
    let accessible_id = format!("authority-change-password-{authority}");
    ui.invoke_when_enabled(&accessible_id).await.unwrap();
    ui.check_appearance("password-popup-submit").await.unwrap();
    ui.enter_text("new-password", password).await.unwrap();
    ui.enter_text("repeat-password", password).await.unwrap();
    ui.invoke_when_enabled("password-popup-submit").await.unwrap();
    if expect_success {
        ui.check_appearance_toast(CHANGE_LOCKING_PASSWORD_SUCCESS).await.unwrap();
    } else {
        ui.check_appearance_toast(CHANGE_LOCKING_PASSWORD_FAIL).await.unwrap();
    }
    ui.check_disappearance("password-popup-submit").await.unwrap();
}

fn set_checkbox(ui: &Driver<ui::MainWindow>, accessible_id: &str, value: bool) {
    let current_value = ui.accessible_checked(accessible_id).unwrap().unwrap();
    if current_value != value {
        ui.invoke_default_action(accessible_id).unwrap();
    }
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
/// dropped, so it must be kept alive until the test is done with the returned path. The path
/// contains [`FILE_PATH_MARKER`], so that the leak detector finds it in the traces.
fn write_temp_image(data: &[u8]) -> (tempfile::NamedTempFile, String) {
    let mut file = tempfile::Builder::new().prefix(FILE_PATH_MARKER).tempfile().unwrap();
    file.write_all(data).unwrap();
    file.flush().unwrap();
    let path = file.path().to_str().unwrap().to_owned();
    (file, path)
}

/// Switches to the "Authorities" tab after the authorities have been loaded from the device.
///
/// Until then, the tab shows the authorities as they were seen before logging in, when their
/// columns are not readable, so e.g. "User1" appears to be enabled. The locking ranges are
/// loaded after the authorities in the same queue, so once they show up and the session is
/// idle, the authorities are up to date.
async fn open_authorities_tab(ui: &Driver<ui::MainWindow>) {
    ui.check_appearance("locking-range-read-lock-enabled-0").await.unwrap();
    ui.check_enabled("logout-submit").await.unwrap();
    ui.single_click_by_label("Authorities", Left).await.unwrap();
}

/// Switches to the "Shadow MBR" tab and waits for its controls to become usable.
async fn open_mbr_tab(ui: &Driver<ui::MainWindow>) {
    ui.single_click_by_label("Shadow MBR", Left).await.unwrap();
    ui.check_enabled("mbr-enabled").await.unwrap();
}

/// Checks one of the "mbr-enabled" or "mbr-done" switches.
async fn check_mbr_switch(ui: &Driver<ui::MainWindow>, switch_id: &str, expected: bool) {
    ui.check_enabled(switch_id).await.unwrap();
    assert_eq!(ui.accessible_checked(switch_id).unwrap(), Some(expected));
}

/// Flips one of the "mbr-enabled" or "mbr-done" switches to the desired state. The change is
/// written to the device immediately, without a separate commit.
async fn set_mbr_switch(ui: &Driver<ui::MainWindow>, switch_id: &str, value: bool) {
    ui.check_enabled(switch_id).await.unwrap();
    assert_eq!(ui.accessible_checked(switch_id).unwrap(), Some(!value));
    ui.invoke_default_action(switch_id).unwrap();
    ui.check_appearance_toast(COMMIT_MBR_CONTROL_SUCCESS).await.unwrap();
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
    ui.invoke_when_enabled("mbr-upload-submit").await.unwrap();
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

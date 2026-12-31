//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::BTreeMap;

use googletest::assert_that;
use googletest::matchers::*;
use rstest::rstest;
use sed_manager::{
    AceExpr, Aces, AuthorityAces, AuthorityPermissions, Error, GlobalAces, GlobalPermissions, LockingRangeAces,
    LockingRangePermissions, MbrAces, MbrPermissions, Permissions,
};
use sed_packet::{Uid, UidRange};
use sed_spec::ace_expr;
use sed_spec::methods::MethodStatus;
use sed_spec::objects::{AccessControlRef, AceRef, AuthorityRef, LockingRangeRef};
use sed_spec::ssc::{EraseMethod, Ssc};
use sed_spec::types::AceOperand;
use sed_spec::uid_registry::core::shared::authority::ANYBODY;
use sed_spec::uid_registry::core::shared::method_id::SET;
use sed_spec::uid_registry::{common, enterprise};
use sed_telemetry::with_tracing;
use sed_tper::Error as TperError;
use sed_virtual_device::{Locking, VirtualDevice};
use tracing::instrument;

use crate::locking_config::common::*;

//------------------------------------------------------------------------------
// Helpers
//------------------------------------------------------------------------------

/// The ACEs which control calling `Set` on the object.
fn acl_of_set(locking_sp: &Locking, object: Uid) -> &[AceRef] {
    let key = AccessControlRef { invoking_id: object, method_id: SET };
    locking_sp.access_control.get(&key).map(|row| row.acl.as_slice()).unwrap_or_default()
}

/// Whether the expression of the ACE can be changed.
fn is_editable(locking_sp: &Locking, ace: AceRef) -> bool {
    !acl_of_set(locking_sp, ace.into()).is_empty()
}

/// Derive the expected ACEs of an Opal-family device from its current tables.
///
/// Only the ACE that belongs to each slot is specified here. The expressions,
/// and whether they are editable, come from the device. Editable expressions
/// are wrapped by `wrap`.
fn expected_aces(device: &VirtualDevice, wrap: fn(Vec<AceOperand>) -> AceExpr) -> Aces {
    device.inspect(|tper| {
        let locking_sp = tper.locking.as_ref().unwrap();
        let expr = |ace: AceRef| {
            let expr = locking_sp.ace.get(&ace).unwrap().boolean_expr.clone().unwrap();
            if is_editable(locking_sp, ace) {
                wrap(expr)
            } else {
                AceExpr::Fixed(expr)
            }
        };
        Aces {
            global: expected_global_aces(expr),
            mbr: locking_sp.mbr.is_some().then(|| expected_mbr_aces(expr)),
            locking_ranges: locking_sp
                .locking
                .keys()
                .map(|uid| (*uid, expected_locking_range_aces(locking_sp, *uid, expr)))
                .collect(),
            authorities: locking_sp
                .authority
                .keys()
                .map(|uid| (*uid, expected_authority_aces(locking_sp, *uid, expr)))
                .collect(),
        }
    })
}

fn expected_global_aces(expr: impl Fn(AceRef) -> AceExpr) -> GlobalAces {
    use common::locking::ace::*;

    GlobalAces {
        read_ace_table: expr(ACE_GET_ALL),
        set_ace_expressions: expr(ACE_SET_BOOLEAN_EXPRESSION),
        read_authority_table: expr(AUTHORITY_GET_ALL),
        read_data_store: expr(DATA_STORE_GET_ALL),
        write_data_store: expr(DATA_STORE_SET_ALL),
    }
}

fn expected_mbr_aces(expr: impl Fn(AceRef) -> AceExpr) -> MbrAces {
    use common::locking::ace::*;

    MbrAces {
        set_enable_to_dor: expr(MBR_CONTROL_ADMINS_SET),
        set_done: expr(MBR_CONTROL_SET_DONE_TO_DOR),
        upload: expr(ADMIN),
    }
}

fn expected_locking_range_aces(
    locking_sp: &Locking,
    uid: LockingRangeRef,
    expr: impl Fn(AceRef) -> AceExpr,
) -> LockingRangeAces {
    use common::locking::ace::*;
    use common::locking::locking::{GLOBAL_RANGE, RANGE};

    let select = |global_range: AceRef, range: UidRange<AceRef>| match uid {
        GLOBAL_RANGE => expr(global_range),
        _ => expr(range.get(RANGE.index_of(uid).unwrap()).unwrap()),
    };

    LockingRangeAces {
        read_start_to_active_key: select(
            LOCKING_GLOBAL_RANGE_GET_RANGE_START_TO_ACTIVE_KEY,
            LOCKING_RANGE_GET_RANGE_START_TO_ACTIVE_KEY,
        ),
        set_read_locked: select(LOCKING_GLOBAL_RANGE_SET_RD_LOCKED, LOCKING_RANGE_SET_RD_LOCKED),
        set_write_locked: select(LOCKING_GLOBAL_RANGE_SET_WR_LOCKED, LOCKING_RANGE_SET_WR_LOCKED),
        erase_128: locking_sp
            .k_aes_128
            .is_some()
            .then(|| select(K_AES_128_GLOBAL_RANGE_GEN_KEY, K_AES_128_RANGE_GEN_KEY)),
        erase_256: locking_sp
            .k_aes_256
            .is_some()
            .then(|| select(K_AES_256_GLOBAL_RANGE_GEN_KEY, K_AES_256_RANGE_GEN_KEY)),
        set_start_to_lor: match uid {
            GLOBAL_RANGE => expr(LOCKING_GLBL_RNG_ADMINS_SET),
            _ => expr(LOCKING_ADMINS_RANGE_START_TO_LOR),
        },
    }
}

fn expected_authority_aces(locking_sp: &Locking, uid: AuthorityRef, expr: impl Fn(AceRef) -> AceExpr) -> AuthorityAces {
    use common::locking::ace::*;
    use common::locking::authority::USER;

    let (common_name_ace, pin_ace) = match USER.index_of(uid) {
        Some(index) => (USER_SET_COMMON_NAME.get(index).unwrap(), C_PIN_USER_SET_PIN.get(index).unwrap()),
        None => (ADMINS_SET_COMMON_NAME, C_PIN_ADMINS_SET_PIN),
    };
    // Class authorities and `Anybody` have no credential.
    let credential = locking_sp.authority.get(&uid).unwrap().credential;

    // Not all ACEs apply to all authorities, e.g. Admin1 cannot be disabled.
    let expr_if_applies = |object: Option<Uid>, ace: AceRef| {
        let applies = object.is_some_and(|object| acl_of_set(locking_sp, object).contains(&ace));
        if applies { expr(ace) } else { AceExpr::Fixed(ace_expr!()) }
    };

    AuthorityAces {
        set_enabled: expr_if_applies(Some(uid.into()), AUTHORITY_SET_ENABLED),
        set_common_name: expr_if_applies(Some(uid.into()), common_name_ace),
        set_pin: expr_if_applies(credential, pin_ace),
    }
}

/// The ACEs of an Enterprise device with 8 bands, none of which are editable.
fn expected_enterprise_aces() -> Aces {
    use enterprise::locking::authority::{BAND_MASTER, BAND_MASTERS, ERASE_MASTER};
    use enterprise::locking::locking::{BAND, GLOBAL_RANGE};

    const NUM_BANDS: usize = 8;

    let nobody = || AceExpr::Fixed(ace_expr!());
    let only = |authority: AuthorityRef| AceExpr::Fixed(ace_expr!(authority));

    // `BandMaster0` owns the global range, and `BandMaster{n}` owns `Band{n}`.
    let ranges = std::iter::once(GLOBAL_RANGE).chain(BAND.take(NUM_BANDS));
    let band_masters = BAND_MASTER.take(NUM_BANDS + 1);

    let range_aces = |owner| LockingRangeAces {
        read_start_to_active_key: only(ANYBODY),
        set_read_locked: only(owner),
        set_write_locked: only(owner),
        erase_128: None,
        erase_256: Some(only(ERASE_MASTER)),
        set_start_to_lor: only(owner),
    };
    let authority_aces = |set_pin| AuthorityAces { set_enabled: nobody(), set_common_name: nobody(), set_pin };

    Aces {
        global: GlobalAces {
            read_ace_table: nobody(),
            set_ace_expressions: nobody(),
            read_authority_table: AceExpr::Fixed(ace_expr!(BAND_MASTERS ERASE_MASTER ||)),
            read_data_store: only(ANYBODY),
            write_data_store: only(BAND_MASTERS),
        },
        mbr: None,
        locking_ranges: ranges.zip(band_masters.clone()).map(|(range, owner)| (range, range_aces(owner))).collect(),
        authorities: [ANYBODY, BAND_MASTERS]
            .map(|uid| (uid, authority_aces(nobody())))
            .into_iter()
            .chain(band_masters.chain([ERASE_MASTER]).map(|uid| (uid, authority_aces(only(uid)))))
            .collect(),
    }
}

//------------------------------------------------------------------------------
// Loading the ACEs: Opal family
//------------------------------------------------------------------------------

#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_as_admin(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_aces(&device, AceExpr::Loaded))));
}

#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_as_user(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;
    enable_user(&device, 0);

    let session = login_as_user(&tper, 0).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_aces(&device, AceExpr::Assumed))));
}

#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_as_anybody(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;

    let session = login_as_anybody(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_aces(&device, AceExpr::Assumed))));
}

/// Whether the ACEs are loaded depends on what the device returns, not on who is
/// logged in.
#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_as_user_with_ace_read_access(#[case] ssc: Ssc) {
    use common::locking::ace::ACE_GET_ALL;
    use common::locking::authority::{ADMINS, USERS};

    let (tper, device) = setup(ssc).await;
    enable_user(&device, 0);
    set_device_ace(&device, ACE_GET_ALL, ace_expr!(ADMINS USERS ||));

    let session = login_as_user(&tper, 0).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_aces(&device, AceExpr::Loaded))));
}

/// Catches loading an ACE into the wrong slot, which is not visible with the
/// preconfiguration, where most ACEs have the same expression.
#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_maps_every_editable_ace_to_its_slot(#[case] ssc: Ssc) {
    use common::locking::ace::ACE_GET_ALL;
    use common::locking::authority::ADMINS;

    let (tper, device) = setup(ssc).await;
    let editable: Vec<_> = device.inspect(|tper| {
        let locking_sp = tper.locking.as_ref().unwrap();
        locking_sp.ace.keys().copied().filter(|ace| is_editable(locking_sp, *ace)).collect()
    });
    for (index, ace) in editable.into_iter().enumerate() {
        let unique = user_uid(index);
        let expr = match ace {
            // Admin1 must still be able to read the ACEs.
            ACE_GET_ALL => ace_expr!(ADMINS unique ||),
            _ => ace_expr!(unique),
        };
        set_device_ace(&device, ace, expr);
    }

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_aces(&device, AceExpr::Loaded))));
}

/// The ACEs that are not editable are hardcoded, and never read from the device.
#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_ignores_device_values_of_fixed_aces(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;
    let expected = expected_aces(&device, AceExpr::Loaded);

    let fixed: Vec<_> = device.inspect(|tper| {
        let locking_sp = tper.locking.as_ref().unwrap();
        locking_sp
            .ace
            .iter()
            // The device grants access to the tables through the `Anybody` ACEs.
            .filter(|(_, ace)| ace.boolean_expr != Some(ace_expr!(ANYBODY)))
            .map(|(uid, _)| *uid)
            .filter(|uid| !is_editable(locking_sp, *uid))
            .collect()
    });
    assert_that!(fixed, not(is_empty()));
    let user2 = user_uid(1);
    for ace in fixed {
        set_device_ace(&device, ace, ace_expr!(user2));
    }

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected)));
}

/// Shadow MBR is optional for these SSCs.
#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn load_without_mbr(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;
    let expected = Aces { mbr: None, ..expected_aces(&device, AceExpr::Loaded) };
    device.modify(|tper| {
        let locking_sp = tper.locking.as_mut().unwrap();
        locking_sp.mbr = None;
        locking_sp.mbr_control = None;
    });

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected)));
}

//------------------------------------------------------------------------------
// Loading the ACEs: Enterprise
//------------------------------------------------------------------------------

#[instrument]
#[tokio::test]
#[with_tracing]
async fn load_enterprise_as_band_master() {
    let tper = setup_tper(Ssc::Enterprise).await;

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_enterprise_aces())));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn load_enterprise_as_erase_master() {
    let tper = setup_tper(Ssc::Enterprise).await;

    let session = login_for_erase(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    assert_that!(aces, ok(eq(&expected_enterprise_aces())));
}

/// `Anybody` can log in, but cannot call `Next` on the `Locking` table.
#[instrument]
#[tokio::test]
#[with_tracing]
async fn load_enterprise_as_anybody_fails() {
    let tper = setup_tper(Ssc::Enterprise).await;

    let session = login_as_anybody(&tper).await.unwrap();
    let aces = session.get_access_control().await;
    let not_authorized = Error::from(TperError::MethodCallFailed(MethodStatus::NotAuthorized));
    assert_that!(aces, err(eq(&not_authorized)));
}

//------------------------------------------------------------------------------
// Permissions according to the loaded ACEs
//------------------------------------------------------------------------------

/// The same permission for everything on the locking range, except for erasing,
/// which is not available without media encryption.
fn uniform_range_permissions(ssc: Ssc, granted: bool) -> LockingRangePermissions {
    LockingRangePermissions {
        read_start_to_active_key: granted,
        set_read_locked: granted,
        set_write_locked: granted,
        erase: matches!(ssc.erase_method(), EraseMethod::GenKey).then_some(granted),
        set_start_to_lor: granted,
    }
}

#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn permissions_as_admin(#[case] ssc: Ssc) {
    let tper = setup_tper(ssc).await;
    let admin1 = editing_authority(ssc);

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await.unwrap();
    let permissions = Permissions::effective_of(admin1, &aces);

    assert_that!(
        permissions.global,
        eq(&GlobalPermissions {
            read_ace_table: true,
            set_ace_expressions: true,
            read_authority_table: true,
            read_data_store: true,
            write_data_store: true
        })
    );
    assert_that!(permissions.mbr, some(eq(&MbrPermissions { set_enabled: true, set_done: true, upload: true })));
    assert_that!(
        permissions.locking_ranges.values().collect::<Vec<_>>(),
        each(eq(&&uniform_range_permissions(ssc, true)))
    );
    assert_that!(permissions.authorities[&admin1].set_enabled, eq(false));
    assert_that!(permissions.authorities[&admin1].set_pin, eq(true));
    assert_that!(permissions.authorities[&user_uid(0)].set_enabled, eq(true));
    assert_that!(permissions.authorities[&user_uid(0)].set_pin, eq(true));
}

#[instrument]
#[tokio::test]
#[with_tracing]
#[rstest]
#[case::opal_1(Ssc::OpalV1)]
#[case::opal_2(Ssc::OpalV2)]
#[case::opalite(Ssc::Opalite)]
#[case::pyrite_1(Ssc::PyriteV1)]
#[case::pyrite_2(Ssc::PyriteV2)]
#[case::ruby(Ssc::Ruby)]
async fn permissions_as_user(#[case] ssc: Ssc) {
    let (tper, device) = setup(ssc).await;
    enable_user(&device, 0);
    let user1 = user_uid(0);

    let session = login_as_user(&tper, 0).await.unwrap();
    let aces = session.get_access_control().await.unwrap();
    let permissions = Permissions::effective_of(user1, &aces);

    assert_that!(
        permissions.global,
        eq(&GlobalPermissions {
            read_ace_table: false,
            set_ace_expressions: false,
            read_authority_table: false,
            read_data_store: false,
            write_data_store: false
        })
    );
    assert_that!(permissions.mbr, some(eq(&MbrPermissions { set_enabled: false, set_done: false, upload: false })));
    assert_that!(
        permissions.locking_ranges.values().collect::<Vec<_>>(),
        each(eq(&&uniform_range_permissions(ssc, false)))
    );
    // Users can only change their own password.
    let authorities: BTreeMap<_, _> = aces
        .authorities
        .keys()
        .map(|uid| (*uid, AuthorityPermissions { set_enabled: false, set_common_name: false, set_pin: *uid == user1 }))
        .collect();
    assert_that!(permissions.authorities, eq(&authorities));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn permissions_as_band_master() {
    let tper = setup_tper(Ssc::Enterprise).await;
    let authority = editing_authority(Ssc::Enterprise);

    let session = login_for_editing(&tper).await.unwrap();
    let aces = session.get_access_control().await.unwrap();
    let permissions = Permissions::effective_of(authority, &aces);

    for (uid, range) in permissions.locking_ranges {
        let is_owner = uid == enterprise::locking::locking::BAND.get(0).unwrap();
        let expected = LockingRangePermissions {
            read_start_to_active_key: true,
            set_read_locked: is_owner,
            set_write_locked: is_owner,
            erase: Some(false),
            set_start_to_lor: is_owner,
        };
        assert_that!(range, eq(&expected), "{uid:?}");
    }
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn permissions_as_erase_master() {
    let tper = setup_tper(Ssc::Enterprise).await;
    let authority = erasing_authority(Ssc::Enterprise);

    let session = login_for_erase(&tper).await.unwrap();
    let aces = session.get_access_control().await.unwrap();
    let permissions = Permissions::effective_of(authority, &aces);

    for (uid, range) in permissions.locking_ranges {
        let expected = LockingRangePermissions {
            read_start_to_active_key: true,
            set_read_locked: false,
            set_write_locked: false,
            erase: Some(true),
            set_start_to_lor: false,
        };
        assert_that!(range, eq(&expected), "{uid:?}");
    }
}

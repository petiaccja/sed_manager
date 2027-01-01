//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::BTreeMap;

use googletest::assert_that;
use googletest::matchers::*;
use rstest::rstest;
use sed_manager::{
    AccessControlPlanError, AceExpr, Aces, AuthorityAces, AuthorityPermissions, Error, GlobalAces, GlobalPermissions,
    LockingRangeAces, LockingRangePermissions, MbrAces, MbrPermissions, Permissions,
};
use sed_packet::Uid;
use sed_spec::ace_expr;
use sed_spec::methods::MethodStatus;
use sed_spec::objects::{AccessControlRef, AceRef, AuthorityRef, LockingRange, LockingRangeRef};
use sed_spec::ssc::{EraseMethod, Ssc};
use sed_spec::types::AceOperand;
use sed_spec::uid_registry::core::shared::authority::ANYBODY;
use sed_spec::uid_registry::core::shared::method_id::SET;
use sed_spec::uid_registry::{common, enterprise};
use sed_telemetry::with_tracing;
use sed_tper::Error as TperError;
use sed_virtual_device::credentials::NEW_PASSWORD;
use sed_virtual_device::{Locking, VirtualDevice};
use tracing::instrument;

use crate::locking_config::common::*;

//------------------------------------------------------------------------------
// Helpers
//------------------------------------------------------------------------------

/// The ACEs which control calling `Set` on the object.
fn acl_of_set_method(locking_sp: &Locking, object: Uid) -> &[AceRef] {
    let key = AccessControlRef { invoking_id: object, method_id: SET };
    locking_sp.access_control.get(&key).map(|row| row.acl.as_slice()).unwrap_or_default()
}

/// Whether the expression of the ACE can be changed.
fn is_ace_editable(locking_sp: &Locking, ace: AceRef) -> bool {
    !acl_of_set_method(locking_sp, ace.into()).is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedAceKind {
    Loaded,
    Assumed,
}

/// Get the expression of an ACE.
///
/// The ACE obtained from the device is wrapped into an [`AceExpr`] depending
/// on `kind`. ACEs that are never editable are returned as fixed.
fn get_ace(sp: &Locking, ace: AceRef, kind: ExpectedAceKind) -> AceExpr {
    let expr = sp.ace.get(&ace).unwrap().boolean_expr.clone().unwrap();
    match kind {
        _ if !is_ace_editable(sp, ace) => AceExpr::Fixed(expr),
        ExpectedAceKind::Loaded => AceExpr::Loaded(expr),
        ExpectedAceKind::Assumed => AceExpr::Assumed(expr),
    }
}

/// Derive the expected ACEs of an Opal-family device from its current tables.
///
/// Only the ACE that belongs to each slot is specified here. The expressions,
/// and whether they are editable, come from the device. Editable expressions
/// are wrapped according to `kind`.
fn expected_opal_family_aces(device: &VirtualDevice, kind: ExpectedAceKind) -> Aces {
    device.inspect(|tper| {
        let locking_sp = tper.locking.as_ref().unwrap();
        let get_ace = |ace: AceRef| get_ace(locking_sp, ace, kind);
        Aces {
            global: expected_global_aces(get_ace),
            mbr: locking_sp.mbr.is_some().then(|| expected_mbr_aces(get_ace)),
            locking_ranges: locking_sp
                .locking
                .keys()
                .map(|uid| (*uid, expected_locking_range_aces(locking_sp, *uid, get_ace)))
                .collect(),
            authorities: locking_sp
                .authority
                .keys()
                .map(|uid| (*uid, expected_authority_aces(locking_sp, *uid, get_ace)))
                .collect(),
        }
    })
}

fn expected_global_aces(get_ace: impl Fn(AceRef) -> AceExpr) -> GlobalAces {
    use common::locking::ace::*;

    GlobalAces {
        read_ace_table: get_ace(ACE_GET_ALL),
        set_ace_expressions: get_ace(ACE_SET_BOOLEAN_EXPRESSION),
        read_authority_table: get_ace(AUTHORITY_GET_ALL),
        read_data_store: get_ace(DATA_STORE_GET_ALL),
        write_data_store: get_ace(DATA_STORE_SET_ALL),
    }
}

fn expected_mbr_aces(get_ace: impl Fn(AceRef) -> AceExpr) -> MbrAces {
    use common::locking::ace::*;

    MbrAces {
        set_enable_to_dor: get_ace(MBR_CONTROL_ADMINS_SET),
        set_done: get_ace(MBR_CONTROL_SET_DONE_TO_DOR),
        upload: get_ace(ADMIN),
    }
}

fn expected_locking_range_aces(
    locking_sp: &Locking,
    locking_range: LockingRangeRef,
    get_ace: impl Fn(AceRef) -> AceExpr,
) -> LockingRangeAces {
    use common::locking::ace::*;
    use common::locking::locking::{GLOBAL_RANGE, RANGE};

    if locking_range == GLOBAL_RANGE {
        LockingRangeAces {
            read_start_to_active_key: get_ace(LOCKING_GLOBAL_RANGE_GET_RANGE_START_TO_ACTIVE_KEY),
            set_read_locked: get_ace(LOCKING_GLOBAL_RANGE_SET_RD_LOCKED),
            set_write_locked: get_ace(LOCKING_GLOBAL_RANGE_SET_WR_LOCKED),
            erase_128: locking_sp.k_aes_128.is_some().then(|| get_ace(K_AES_128_GLOBAL_RANGE_GEN_KEY)),
            erase_256: locking_sp.k_aes_256.is_some().then(|| get_ace(K_AES_256_GLOBAL_RANGE_GEN_KEY)),
            set_start_to_lor: get_ace(LOCKING_GLBL_RNG_ADMINS_SET),
        }
    } else {
        let index = RANGE.index_of(locking_range).unwrap();
        LockingRangeAces {
            read_start_to_active_key: get_ace(LOCKING_RANGE_GET_RANGE_START_TO_ACTIVE_KEY.get(index).unwrap()),
            set_read_locked: get_ace(LOCKING_RANGE_SET_RD_LOCKED.get(index).unwrap()),
            set_write_locked: get_ace(LOCKING_RANGE_SET_WR_LOCKED.get(index).unwrap()),
            erase_128: locking_sp.k_aes_128.is_some().then(|| get_ace(K_AES_128_RANGE_GEN_KEY.get(index).unwrap())),
            erase_256: locking_sp.k_aes_256.is_some().then(|| get_ace(K_AES_256_RANGE_GEN_KEY.get(index).unwrap())),
            set_start_to_lor: get_ace(LOCKING_ADMINS_RANGE_START_TO_LOR),
        }
    }
}

fn expected_authority_aces(
    locking_sp: &Locking,
    authority: AuthorityRef,
    get_ace: impl Fn(AceRef) -> AceExpr,
) -> AuthorityAces {
    use common::locking::ace::*;
    use common::locking::authority::USER;

    let (common_name_ace, pin_ace) = match USER.index_of(authority) {
        Some(index) => (USER_SET_COMMON_NAME.get(index).unwrap(), C_PIN_USER_SET_PIN.get(index).unwrap()),
        None => (ADMINS_SET_COMMON_NAME, C_PIN_ADMINS_SET_PIN),
    };
    // Class authorities and `Anybody` have no credential.
    let credential = locking_sp.authority.get(&authority).unwrap().credential;

    // Not all ACEs apply to all authorities, e.g. Admin1 cannot be disabled.
    let expr_if_applies = |object: Option<Uid>, ace: AceRef| {
        let applies = object.is_some_and(|object| acl_of_set_method(locking_sp, object).contains(&ace));
        if applies { get_ace(ace) } else { AceExpr::Fixed(ace_expr!()) }
    };

    AuthorityAces {
        set_enabled: expr_if_applies(Some(authority.into()), AUTHORITY_SET_ENABLED),
        set_common_name: expr_if_applies(Some(authority.into()), common_name_ace),
        set_pin: expr_if_applies(credential, pin_ace),
    }
}

/// Derive the expected ACEs of an Enterprise device from its current tables.
///
/// Like [`expected_opal_family_aces`], but different ACEs belong to the slots,
/// and none of them are editable.
fn expected_enterprise_aces(device: &VirtualDevice) -> Aces {
    device.inspect(|tper| {
        let locking_sp = tper.locking.as_ref().unwrap();
        // The kind has no effect, because the ACEs are not editable.
        let get_ace = |ace: AceRef| get_ace(locking_sp, ace, ExpectedAceKind::Loaded);
        // There are no ACEs to derive the MBR slots from.
        assert!(locking_sp.mbr.is_none(), "the Enterprise virtual device has no MBR");
        Aces {
            global: expected_enterprise_global_aces(get_ace),
            mbr: None,
            locking_ranges: locking_sp
                .locking
                .keys()
                .map(|uid| (*uid, expected_enterprise_locking_range_aces(locking_sp, *uid, get_ace)))
                .collect(),
            authorities: locking_sp
                .authority
                .keys()
                .map(|uid| (*uid, expected_enterprise_authority_aces(*uid, get_ace)))
                .collect(),
        }
    })
}

fn expected_enterprise_global_aces(get_ace: impl Fn(AceRef) -> AceExpr) -> GlobalAces {
    use enterprise::locking::ace::*;

    GlobalAces {
        // The ACE table is not accessible at all.
        read_ace_table: AceExpr::Fixed(ace_expr!()),
        set_ace_expressions: AceExpr::Fixed(ace_expr!()),
        // Each master can read only a part of the table.
        read_authority_table: get_ace(ANY_MASTER),
        read_data_store: get_ace(ANYBODY),
        write_data_store: get_ace(BAND_MASTERS),
    }
}

fn expected_enterprise_locking_range_aces(
    locking_sp: &Locking,
    locking_range: LockingRangeRef,
    get_ace: impl Fn(AceRef) -> AceExpr,
) -> LockingRangeAces {
    use enterprise::locking::ace::*;
    use enterprise::locking::locking::{BAND, GLOBAL_RANGE};

    // `BandMaster0` owns the global range, and `BandMaster{n}` owns `Band{n}`.
    let owner_index = match locking_range {
        GLOBAL_RANGE => 0,
        _ => BAND.index_of(locking_range).unwrap() + 1,
    };
    let set_band_ace = BAND_MASTER_SET_BAND.get(owner_index).unwrap();

    LockingRangeAces {
        read_start_to_active_key: get_ace(ANYBODY_GET_BAND),
        set_read_locked: get_ace(set_band_ace),
        set_write_locked: get_ace(set_band_ace),
        erase_128: locking_sp.k_aes_128.is_some().then(|| get_ace(ERASE_MASTER)),
        erase_256: locking_sp.k_aes_256.is_some().then(|| get_ace(ERASE_MASTER)),
        set_start_to_lor: get_ace(set_band_ace),
    }
}

fn expected_enterprise_authority_aces(authority: AuthorityRef, get_ace: impl Fn(AceRef) -> AceExpr) -> AuthorityAces {
    use enterprise::locking::ace::{BAND_MASTER_SET_SELF, ERASE_MASTER_SET_SELF};
    use enterprise::locking::authority::{BAND_MASTER, ERASE_MASTER};

    let pin_ace = match authority {
        ERASE_MASTER => Some(ERASE_MASTER_SET_SELF),
        // `Anybody` and the `BandMasters` class have no password.
        _ => BAND_MASTER.index_of(authority).map(|index| BAND_MASTER_SET_SELF.get(index).unwrap()),
    };

    AuthorityAces {
        set_enabled: AceExpr::Fixed(ace_expr!()),
        set_common_name: AceExpr::Fixed(ace_expr!()),
        set_pin: pin_ace.map_or(AceExpr::Fixed(ace_expr!()), get_ace),
    }
}

//------------------------------------------------------------------------------
// Loading the ACEs: Opal family
//------------------------------------------------------------------------------

mod opal_family {
    use super::*;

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
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Loaded);
        assert_that!(aces, ok(eq(&expected)));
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
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Assumed);
        assert_that!(aces, ok(eq(&expected)));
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
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Assumed);
        assert_that!(aces, ok(eq(&expected)));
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
    async fn load_as_user_with_ace_read_access(#[case] ssc: Ssc) {
        use common::locking::ace::ACE_GET_ALL;
        use common::locking::authority::{ADMINS, USERS};

        let (tper, device) = setup(ssc).await;
        enable_user(&device, 0);
        set_device_ace(&device, ACE_GET_ALL, ace_expr!(ADMINS USERS ||));

        let session = login_as_user(&tper, 0).await.unwrap();
        let aces = session.get_access_control().await;
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Loaded);
        assert_that!(aces, ok(eq(&expected)));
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
    async fn ace_to_slot_mapping_is_correct(#[case] ssc: Ssc) {
        // This test sets a unique expression for every ACE.
        //
        // This way, it can detect if an ACE is loaded into the wrong slot. That would mean the helper
        // function to get the expected ACEs in this module disagrees with the live implementation on
        // which ACE goes into which slot.

        use common::locking::ace::ACE_GET_ALL;
        use common::locking::authority::ADMINS;

        let (tper, device) = setup(ssc).await;
        let editable: Vec<_> = device.inspect(|tper| {
            let locking_sp = tper.locking.as_ref().unwrap();
            locking_sp.ace.keys().copied().filter(|ace| is_ace_editable(locking_sp, *ace)).collect()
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
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Loaded);
        assert_that!(aces, ok(eq(&expected)));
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
    async fn fixed_aces_are_not_loaded_via_get(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let expected = expected_opal_family_aces(&device, ExpectedAceKind::Loaded);

        let fixed: Vec<_> = device.inspect(|tper| {
            let locking_sp = tper.locking.as_ref().unwrap();
            locking_sp
                .ace
                .iter()
                // The device grants access to the tables through the `Anybody` ACEs.
                .filter(|(_, ace)| ace.boolean_expr != Some(ace_expr!(ANYBODY)))
                .map(|(uid, _)| *uid)
                .filter(|uid| !is_ace_editable(locking_sp, *uid))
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

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    #[rstest]
    #[case::pyrite_1(Ssc::PyriteV1)]
    #[case::pyrite_2(Ssc::PyriteV2)]
    #[case::ruby(Ssc::Ruby)]
    async fn load_when_device_has_no_mbr(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let expected = Aces { mbr: None, ..expected_opal_family_aces(&device, ExpectedAceKind::Loaded) };
        device.modify(|tper| {
            let locking_sp = tper.locking.as_mut().unwrap();
            locking_sp.mbr = None;
            locking_sp.mbr_control = None;
        });

        let session = login_for_editing(&tper).await.unwrap();
        let aces = session.get_access_control().await;
        assert_that!(aces, ok(eq(&expected)));
    }
}

//------------------------------------------------------------------------------
// Loading the ACEs: Enterprise
//------------------------------------------------------------------------------

mod enterprise_ {
    use super::*;

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn load_as_band_master() {
        let (tper, device) = setup(Ssc::Enterprise).await;

        let session = login_for_editing(&tper).await.unwrap();
        let aces = session.get_access_control().await;
        let expected = expected_enterprise_aces(&device);
        assert_that!(aces, ok(eq(&expected)));
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn load_as_erase_master() {
        let (tper, device) = setup(Ssc::Enterprise).await;

        let session = login_for_erase(&tper).await.unwrap();
        let aces = session.get_access_control().await;
        let expected = expected_enterprise_aces(&device);
        assert_that!(aces, ok(eq(&expected)));
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn load_as_anybody_fails() {
        // `Anybody` is not authorized to call `Next` on the `Locking` table.
        let tper = setup_tper(Ssc::Enterprise).await;

        let session = login_as_anybody(&tper).await.unwrap();
        let aces = session.get_access_control().await;
        let not_authorized = Error::from(TperError::MethodCallFailed(MethodStatus::NotAuthorized));
        assert_that!(aces, err(eq(&not_authorized)));
    }
}

//------------------------------------------------------------------------------
// Permissions according to the loaded ACEs
//------------------------------------------------------------------------------

mod permissions {
    use super::*;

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
            .map(|uid| {
                (*uid, AuthorityPermissions { set_enabled: false, set_common_name: false, set_pin: *uid == user1 })
            })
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
}

//------------------------------------------------------------------------------
// Setting the ACEs
//------------------------------------------------------------------------------

mod set {
    use super::*;

    use common::locking::ace::{
        ACE_GET_ALL, C_PIN_USER_SET_PIN, DATA_STORE_GET_ALL, LOCKING_GLOBAL_RANGE_SET_RD_LOCKED,
    };
    use common::locking::authority::{ADMINS, USERS};
    use common::locking::locking::GLOBAL_RANGE;

    /// The expressions of all ACEs of the locking SP.
    fn device_aces(device: &VirtualDevice) -> BTreeMap<AceRef, Option<Vec<AceOperand>>> {
        device.inspect(|tper| {
            let locking_sp = tper.locking.as_ref().unwrap();
            locking_sp.ace.iter().map(|(uid, ace)| (*uid, ace.boolean_expr.clone())).collect()
        })
    }

    /// An expression that differs from the preconfiguration.
    fn changed() -> AceExpr {
        AceExpr::Loaded(ace_expr!(ADMINS USERS ||))
    }

    fn not_authorized_to_update() -> Error {
        Error::AccessControlUpdateFailed(TperError::MethodCallFailed(MethodStatus::NotAuthorized))
    }

    /// Give every editable ACE an expression of its own.
    fn set_unique_aces(device: &VirtualDevice) {
        let editable: Vec<_> = device.inspect(|tper| {
            let locking_sp = tper.locking.as_ref().unwrap();
            locking_sp.ace.keys().copied().filter(|ace| is_ace_editable(locking_sp, *ace)).collect()
        });
        for (index, ace) in editable.into_iter().enumerate() {
            let unique = user_uid(index);
            let expr = match ace {
                // Admin1 must still be able to read the ACEs.
                ACE_GET_ALL => ace_expr!(ADMINS unique ||),
                _ => ace_expr!(unique),
            };
            set_device_ace(device, ace, expr);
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
    async fn unchanged(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let before = device_aces(&device);

        let session = login_for_editing(&tper).await.unwrap();
        let current = session.get_access_control().await.unwrap();
        let result = session.set_access_control(Some(&current), &current).await;

        assert_that!(result, ok(anything()));
        assert_eq!(device_aces(&device), before);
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
    async fn every_slot_is_written_to_its_ace(#[case] ssc: Ssc) {
        // The reference device has the expressions set directly, and the test's
        // own slot mapping tells which slot each of them belongs to.
        let (_, reference) = setup(ssc).await;
        set_unique_aces(&reference);
        let desired = expected_opal_family_aces(&reference, ExpectedAceKind::Loaded);

        let (tper, device) = setup(ssc).await;
        let session = login_for_editing(&tper).await.unwrap();
        let current = session.get_access_control().await.unwrap();
        let result = session.set_access_control(Some(&current), &desired).await;

        assert_that!(result, ok(anything()));
        assert_eq!(device_aces(&device), device_aces(&reference));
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
    async fn grant_and_revoke_take_effect(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        enable_user(&device, 0);
        let user1 = user_uid(0);

        let set_range_as_user1 = async |changes: LockingRange| {
            let session = tper.start_session(ssc.secondary_sp(), Some(user1), Some(NEW_PASSWORD)).await.unwrap();
            let result = session.set_object(GLOBAL_RANGE, changes).await;
            session.close().await.unwrap();
            result
        };
        let set_read_locked_ace = async |expr: Vec<AceOperand>| {
            let session = login_for_editing(&tper).await.unwrap();
            let mut desired = session.get_access_control().await.unwrap();
            desired.locking_ranges.get_mut(&GLOBAL_RANGE).unwrap().set_read_locked = AceExpr::Loaded(expr);
            session.set_access_control(None, &desired).await.unwrap();
            session.close().await.unwrap();
        };
        let read_lock = LockingRange { read_locked: Some(true), ..Default::default() };
        let write_lock = LockingRange { write_locked: Some(true), ..Default::default() };
        let denied = TperError::MethodCallFailed(MethodStatus::NotAuthorized);

        assert_that!(set_range_as_user1(read_lock.clone()).await, err(eq(&denied)));

        set_read_locked_ace(ace_expr!(ADMINS user1 ||)).await;
        assert_that!(set_range_as_user1(read_lock.clone()).await, ok(anything()));
        assert_that!(set_range_as_user1(write_lock).await, err(eq(&denied)));

        set_read_locked_ace(ace_expr!(ADMINS)).await;
        assert_that!(set_range_as_user1(read_lock).await, err(eq(&denied)));
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    #[rstest]
    #[case::opal_1(Ssc::OpalV1)]
    #[case::opal_2(Ssc::OpalV2)]
    #[case::ruby(Ssc::Ruby)]
    async fn stale_expected(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let session = login_for_editing(&tper).await.unwrap();
        let expected = session.get_access_control().await.unwrap();
        set_device_ace(&device, DATA_STORE_GET_ALL, ace_expr!(USERS));
        let before = device_aces(&device);

        let mut desired = expected.clone();
        desired.global.write_data_store = changed();
        let result = session.set_access_control(Some(&expected), &desired).await;

        let stale = Error::from(AccessControlPlanError::CurrentNotMatchingExpected);
        assert_that!(result, err(eq(&stale)));
        assert_eq!(device_aces(&device), before);
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn fixed_ace_rejects_the_whole_update() {
        // Opal 1 does not allow changing who can set the PIN of a user.
        let (tper, device) = setup(Ssc::OpalV1).await;
        let before = device_aces(&device);

        let session = login_for_editing(&tper).await.unwrap();
        let mut desired = session.get_access_control().await.unwrap();
        desired.global.read_data_store = changed();
        desired.authorities.get_mut(&user_uid(0)).unwrap().set_pin = changed();
        let result = session.set_access_control(None, &desired).await;

        let fixed = Error::from(AccessControlPlanError::CannotSetFixedAce { ace: AceRef::null() });
        assert_that!(result, err(eq(&fixed)));
        assert_eq!(device_aces(&device), before);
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
    async fn without_read_access(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        enable_user(&device, 0);
        let before = device_aces(&device);

        let session = login_as_user(&tper, 0).await.unwrap();
        let current = session.get_access_control().await.unwrap();
        let mut desired = current.clone();
        desired.global.read_data_store = changed();

        // `Assumed` values never match, so compare-and-swap can't succeed.
        let result = session.set_access_control(Some(&current), &desired).await;
        let stale = Error::from(AccessControlPlanError::CurrentNotMatchingExpected);
        assert_that!(result, err(eq(&stale)));

        // A forced write is attempted, but the device denies it.
        let result = session.set_access_control(None, &desired).await;
        assert_that!(result, err(eq(&not_authorized_to_update())));
        assert_eq!(device_aces(&device), before);
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn with_read_access_but_without_write_access() {
        let (tper, device) = setup(Ssc::OpalV2).await;
        enable_user(&device, 0);
        set_device_ace(&device, ACE_GET_ALL, ace_expr!(ADMINS USERS ||));
        let before = device_aces(&device);

        let session = login_as_user(&tper, 0).await.unwrap();
        let current = session.get_access_control().await.unwrap();
        let mut desired = current.clone();
        desired.global.read_data_store = changed();
        let result = session.set_access_control(Some(&current), &desired).await;

        assert_that!(result, err(eq(&not_authorized_to_update())));
        assert_eq!(device_aces(&device), before);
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
    async fn forced_write_restores_read_access(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let before = device_aces(&device);
        set_device_ace(&device, ACE_GET_ALL, ace_expr!(USERS));

        let session = login_for_editing(&tper).await.unwrap();
        let mut desired = session.get_access_control().await.unwrap();
        assert!(desired.global.read_ace_table.is_assumed());
        // The same operands as the assumed value, which must still be written.
        desired.global.read_ace_table = AceExpr::Loaded(ace_expr!(ADMINS));
        let result = session.set_access_control(None, &desired).await;

        assert_that!(result, ok(anything()));
        assert_eq!(device_aces(&device), before);
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    #[rstest]
    #[case::opal_2(Ssc::OpalV2)]
    #[case::ruby(Ssc::Ruby)]
    async fn partial_failure(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        // Make the device refuse the second one of the three writes.
        device.modify(|tper| {
            let locking_sp = tper.locking.as_mut().unwrap();
            let key = AccessControlRef { invoking_id: LOCKING_GLOBAL_RANGE_SET_RD_LOCKED.into(), method_id: SET };
            assert!(locking_sp.access_control.remove(&key).is_some());
        });
        let before = device_aces(&device);

        let session = login_for_editing(&tper).await.unwrap();
        let current = session.get_access_control().await.unwrap();
        let mut desired = current.clone();
        desired.global.read_data_store = changed();
        // Without its `Set` row, the ACE looks editable to the planner still.
        desired.locking_ranges.get_mut(&GLOBAL_RANGE).unwrap().set_read_locked = changed();
        desired.authorities.get_mut(&user_uid(0)).unwrap().set_pin = changed();
        let result = session.set_access_control(Some(&current), &desired).await;

        assert_that!(result, err(eq(&not_authorized_to_update())));
        let after = device_aces(&device);
        assert_eq!(after[&DATA_STORE_GET_ALL], Some(changed().into()));
        assert_eq!(after[&LOCKING_GLOBAL_RANGE_SET_RD_LOCKED], before[&LOCKING_GLOBAL_RANGE_SET_RD_LOCKED]);
        let user_pin_ace = C_PIN_USER_SET_PIN.get(0).unwrap();
        assert_eq!(after[&user_pin_ace], before[&user_pin_ace]);
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    #[rstest]
    #[case::pyrite_1(Ssc::PyriteV1)]
    #[case::pyrite_2(Ssc::PyriteV2)]
    #[case::ruby(Ssc::Ruby)]
    async fn device_without_mbr(#[case] ssc: Ssc) {
        let (tper, device) = setup(ssc).await;
        let with_mbr = expected_opal_family_aces(&device, ExpectedAceKind::Loaded);
        device.modify(|tper| {
            let locking_sp = tper.locking.as_mut().unwrap();
            locking_sp.mbr = None;
            locking_sp.mbr_control = None;
        });
        let session = login_for_editing(&tper).await.unwrap();
        let current = session.get_access_control().await.unwrap();

        let result = session.set_access_control(None, &with_mbr).await;
        assert_that!(result, err(eq(&Error::from(AccessControlPlanError::MissingMbr))));

        let mut desired = current.clone();
        desired.global.read_data_store = changed();
        let result = session.set_access_control(Some(&current), &desired).await;
        assert_that!(result, ok(anything()));
        assert_that!(session.get_access_control().await, ok(eq(&desired)));
    }

    #[instrument]
    #[tokio::test]
    #[with_tracing]
    async fn enterprise() {
        let (tper, device) = setup(Ssc::Enterprise).await;
        let before = device_aces(&device);
        let session = login_for_editing(&tper).await.unwrap();
        let current = session.get_access_control().await.unwrap();

        assert_that!(session.set_access_control(Some(&current), &current).await, ok(anything()));

        let mut desired = current.clone();
        desired.global.read_data_store = changed();
        let result = session.set_access_control(Some(&current), &desired).await;
        let fixed = Error::from(AccessControlPlanError::CannotSetFixedAce { ace: AceRef::null() });
        assert_that!(result, err(eq(&fixed)));
        assert_eq!(device_aces(&device), before);
    }
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::BTreeMap;

use sed_spec::{
    objects::{AceRef, AuthorityRef, LockingRangeRef},
    ssc::Ssc,
    types::AceOperand,
};
use thiserror::Error;

use crate::{AceExpr, Aces, GlobalAces, MbrAces, locking_config::access_control::aces::AceSource};

use super::{AuthorityAces, LockingRangeAces};

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum AccessControlPlanError {
    #[error("The current access control configuration does not match the expected configuration")]
    CurrentNotMatchingExpected,
    #[error("The ACE `{ace}` is fixed and cannot be set")]
    CannotSetFixedAce { ace: AceRef },
    #[error("The current value of the ACE `{ace}` is unknown, therefore it cannot be set")]
    CannotSetUnknownAce { ace: AceRef },
    #[error(
        "The current value of the ACEs of the locking range `{locking_range}` is unknown, therefore they cannot be set"
    )]
    MissingLockingRange { locking_range: LockingRangeRef },
    #[error("The current value of the ACEs of the authority `{authority}` is unknown, therefore they cannot be set")]
    MissingAuthority { authority: AuthorityRef },
    #[error("The current value of the MBR ACEs is unknown, therefore they cannot be set")]
    MissingMbr,
}

/// A new boolean expression to be written into an ACE.
type AceWrite = (AceRef, Vec<AceOperand>);

/// Plan the writes that bring the ACEs of the device from `current` to
/// `desired`.
///
/// Only [`Loaded`] expressions of `desired` are written, and only when they are
/// not known to be on the device already. [`Assumed`] values of `current` are
/// always overwritten.
///
/// [`Loaded`]: AceExpr::Loaded
/// [`Assumed`]: AceExpr::Assumed
pub fn plan_aces(ssc: Ssc, current: &Aces, desired: &Aces) -> Result<Vec<AceWrite>, AccessControlPlanError> {
    let Aces { global, mbr, locking_ranges, authorities } = desired;

    let updates = [
        plan_global_aces(ssc, &current.global, global)?,
        match (&current.mbr, mbr) {
            (Some(current), Some(desired)) => plan_mbr_aces(ssc, current, desired)?,
            (None, Some(_)) => return Err(AccessControlPlanError::MissingMbr),
            (_, None) => vec![],
        },
        plan_locking_range_aces(ssc, &current.locking_ranges, locking_ranges)?,
        plan_authority_aces(ssc, &current.authorities, authorities)?,
    ];

    Ok(updates.into_iter().flatten().collect())
}

fn plan_global_aces(
    ssc: Ssc,
    current: &GlobalAces,
    desired: &GlobalAces,
) -> Result<Vec<AceWrite>, AccessControlPlanError> {
    let GlobalAces { read_ace_table, set_ace_expressions, read_authority_table, read_data_store, write_data_store } =
        desired;

    let updates = [
        plan_ace(GlobalAces::read_ace_table_source(ssc), &current.read_ace_table, read_ace_table)?,
        plan_ace(GlobalAces::set_ace_expressions_source(ssc), &current.set_ace_expressions, set_ace_expressions)?,
        plan_ace(GlobalAces::read_authority_table_source(ssc), &current.read_authority_table, read_authority_table)?,
        plan_ace(GlobalAces::read_data_store_source(ssc), &current.read_data_store, read_data_store)?,
        plan_ace(GlobalAces::write_data_store_source(ssc), &current.write_data_store, write_data_store)?,
    ];
    Ok(updates.into_iter().flatten().collect())
}

fn plan_mbr_aces(ssc: Ssc, current: &MbrAces, desired: &MbrAces) -> Result<Vec<AceWrite>, AccessControlPlanError> {
    let MbrAces { set_enable_to_dor, set_done, upload } = desired;

    let updates = [
        plan_ace(MbrAces::set_enable_to_dor_source(ssc), &current.set_enable_to_dor, set_enable_to_dor)?,
        plan_ace(MbrAces::set_done_source(ssc), &current.set_done, set_done)?,
        plan_ace(MbrAces::upload_source(ssc), &current.upload, upload)?,
    ];
    Ok(updates.into_iter().flatten().collect())
}

fn plan_locking_range_aces(
    ssc: Ssc,
    current: &BTreeMap<LockingRangeRef, LockingRangeAces>,
    desired: &BTreeMap<LockingRangeRef, LockingRangeAces>,
) -> Result<Vec<AceWrite>, AccessControlPlanError> {
    let mut updates = Vec::new();

    for (locking_range, desired) in desired {
        let Some(current) = current.get(locking_range) else {
            return Err(AccessControlPlanError::MissingLockingRange { locking_range: *locking_range });
        };
        let LockingRangeAces {
            read_start_to_active_key,
            set_read_locked,
            set_write_locked,
            erase_128,
            erase_256,
            set_start_to_lor,
        } = desired;

        let locking_range_updates = [
            plan_ace(
                LockingRangeAces::read_start_to_active_key_source(*locking_range, ssc),
                &current.read_start_to_active_key,
                read_start_to_active_key,
            )?,
            plan_ace(
                LockingRangeAces::set_read_locked_source(*locking_range, ssc),
                &current.set_read_locked,
                set_read_locked,
            )?,
            plan_ace(
                LockingRangeAces::set_write_locked_source(*locking_range, ssc),
                &current.set_write_locked,
                set_write_locked,
            )?,
            plan_optional_ace(
                LockingRangeAces::erase_128_source(*locking_range, ssc),
                current.erase_128.as_ref(),
                erase_128.as_ref(),
            )?,
            plan_optional_ace(
                LockingRangeAces::erase_256_source(*locking_range, ssc),
                current.erase_256.as_ref(),
                erase_256.as_ref(),
            )?,
            plan_ace(
                LockingRangeAces::set_start_to_lor_source(*locking_range, ssc),
                &current.set_start_to_lor,
                set_start_to_lor,
            )?,
        ];
        updates.extend(locking_range_updates.into_iter().flatten());
    }

    Ok(updates)
}

fn plan_authority_aces(
    ssc: Ssc,
    current: &BTreeMap<AuthorityRef, AuthorityAces>,
    desired: &BTreeMap<AuthorityRef, AuthorityAces>,
) -> Result<Vec<AceWrite>, AccessControlPlanError> {
    let mut updates = Vec::new();

    for (authority, desired) in desired {
        let Some(current) = current.get(authority) else {
            return Err(AccessControlPlanError::MissingAuthority { authority: *authority });
        };
        let AuthorityAces { set_enabled, set_common_name, set_pin } = desired;

        let authority_updates = [
            plan_ace(AuthorityAces::set_enabled_source(*authority, ssc), &current.set_enabled, set_enabled)?,
            plan_ace(
                AuthorityAces::set_common_name_source(*authority, ssc),
                &current.set_common_name,
                set_common_name,
            )?,
            plan_ace(AuthorityAces::set_pin_source(*authority, ssc), &current.set_pin, set_pin)?,
        ];
        updates.extend(authority_updates.into_iter().flatten());
    }

    Ok(updates)
}

fn plan_ace(
    source: AceSource,
    current: &AceExpr,
    desired: &AceExpr,
) -> Result<Option<AceWrite>, AccessControlPlanError> {
    let write = requested_write(source, desired)?;
    Ok(write.filter(|_| !desired.matches(current)))
}

/// Like [`plan_ace`], for ACEs which not all devices have.
fn plan_optional_ace(
    source: AceSource,
    current: Option<&AceExpr>,
    desired: Option<&AceExpr>,
) -> Result<Option<AceWrite>, AccessControlPlanError> {
    let Some(desired) = desired else {
        return Ok(None);
    };
    match current {
        Some(current) => plan_ace(source, current, desired),
        None => match requested_write(source, desired)? {
            Some((ace, _)) => Err(AccessControlPlanError::CannotSetUnknownAce { ace }),
            None => Ok(None),
        },
    }
}

/// The write that `desired` asks for, regardless of what's currently on the
/// device.
///
/// Returns [`None`] if `desired` does not ask for a write, and an error if it
/// asks for one that the device does not allow.
///
/// For editable ACEs, only [`Loaded`] expressions ask for a write. For fixed
/// ACEs, any expression that differs from the fixed one does, except for an
/// empty [`Fixed`], which means unspecified.
///
/// [`Loaded`]: AceExpr::Loaded
/// [`Fixed`]: AceExpr::Fixed
fn requested_write(source: AceSource, desired: &AceExpr) -> Result<Option<AceWrite>, AccessControlPlanError> {
    match source {
        AceSource::Fixed(operands) => {
            let unspecified = desired.is_fixed() && desired.is_empty();
            if unspecified || operands == desired.operands() {
                Ok(None)
            } else {
                // TODO: no function currently gives us the ACE reference for fixed ACEs.
                Err(AccessControlPlanError::CannotSetFixedAce { ace: AceRef::null() })
            }
        }
        AceSource::Editable { ace, .. } => Ok(desired.is_loaded().then(|| (ace, desired.operands().to_vec()))),
    }
}

#[cfg(test)]
mod tests {
    use googletest::assert_that;
    use googletest::matchers::*;
    use rstest::rstest;
    use sed_spec::ace_expr;
    use sed_spec::uid_registry::common::locking::ace::{ACE_GET_ALL, K_AES_128_GLOBAL_RANGE_GEN_KEY};
    use sed_spec::uid_registry::common::locking::authority::{ADMINS, USER, USERS};
    use sed_spec::uid_registry::common::locking::locking::{GLOBAL_RANGE, RANGE};

    use super::*;

    fn loaded() -> AceExpr {
        AceExpr::Loaded(ace_expr!(ADMINS))
    }

    fn loaded_other() -> AceExpr {
        AceExpr::Loaded(ace_expr!(USERS))
    }

    fn assumed() -> AceExpr {
        AceExpr::Assumed(ace_expr!(ADMINS))
    }

    fn fixed_empty() -> AceExpr {
        AceExpr::Fixed(ace_expr!())
    }

    fn editable() -> AceSource {
        AceSource::Editable { ace: ACE_GET_ALL, default: ace_expr!(ADMINS) }
    }

    #[rstest]
    #[case::unchanged(loaded(), loaded(), None)]
    #[case::changed(loaded(), loaded_other(), Some(ace_expr!(USERS)))]
    #[case::restore_assumed(assumed(), loaded(), Some(ace_expr!(ADMINS)))]
    #[case::change_assumed(assumed(), loaded_other(), Some(ace_expr!(USERS)))]
    #[case::desired_assumed(loaded_other(), assumed(), None)]
    #[case::desired_fixed(loaded_other(), fixed_empty(), None)]
    fn plan_editable_ace(#[case] current: AceExpr, #[case] desired: AceExpr, #[case] written: Option<Vec<AceOperand>>) {
        let update = plan_ace(editable(), &current, &desired);
        assert_eq!(update, Ok(written.map(|operands| (ACE_GET_ALL, operands))));
    }

    #[rstest]
    #[case::omitted(Some(loaded()), None)]
    #[case::omitted_and_missing(None, None)]
    #[case::missing_and_not_written(None, Some(assumed()))]
    fn plan_optional_ace_without_update(#[case] current: Option<AceExpr>, #[case] desired: Option<AceExpr>) {
        let update = plan_optional_ace(editable(), current.as_ref(), desired.as_ref());
        assert_eq!(update, Ok(None));
    }

    #[test]
    fn plan_optional_ace_with_update() {
        let update = plan_optional_ace(editable(), Some(&loaded()), Some(&loaded_other()));
        assert_eq!(update, Ok(Some((ACE_GET_ALL, ace_expr!(USERS)))));
    }

    #[test]
    fn plan_optional_ace_with_missing_current() {
        let update = plan_optional_ace(editable(), None, Some(&loaded()));
        assert_eq!(update, Err(AccessControlPlanError::CannotSetUnknownAce { ace: ACE_GET_ALL }));
    }

    #[rstest]
    #[case::same_operands(AceExpr::Fixed(ace_expr!(ADMINS)), true)]
    #[case::same_operands_loaded(loaded(), true)]
    #[case::unspecified(fixed_empty(), true)]
    #[case::different_fixed(AceExpr::Fixed(ace_expr!(USERS)), false)]
    #[case::different_loaded(loaded_other(), false)]
    #[case::empty_loaded(AceExpr::Loaded(ace_expr!()), false)]
    fn plan_fixed_ace(#[case] desired: AceExpr, #[case] accepted: bool) {
        let source = AceSource::Fixed(ace_expr!(ADMINS));
        let update = plan_ace(source, &AceExpr::Fixed(ace_expr!(ADMINS)), &desired);
        let expected = match accepted {
            true => Ok(None),
            false => Err(AccessControlPlanError::CannotSetFixedAce { ace: AceRef::null() }),
        };
        assert_eq!(update, expected);
    }

    fn global_aces() -> GlobalAces {
        GlobalAces {
            read_ace_table: loaded(),
            set_ace_expressions: fixed_empty(),
            read_authority_table: loaded(),
            read_data_store: loaded(),
            write_data_store: loaded(),
        }
    }

    fn mbr_aces() -> MbrAces {
        MbrAces { set_enable_to_dor: fixed_empty(), set_done: loaded(), upload: fixed_empty() }
    }

    fn range_aces(erase_128: Option<AceExpr>) -> LockingRangeAces {
        LockingRangeAces {
            read_start_to_active_key: loaded(),
            set_read_locked: loaded(),
            set_write_locked: loaded(),
            erase_128,
            erase_256: None,
            set_start_to_lor: fixed_empty(),
        }
    }

    fn authority_aces() -> AuthorityAces {
        AuthorityAces { set_enabled: fixed_empty(), set_common_name: fixed_empty(), set_pin: loaded() }
    }

    fn aces() -> Aces {
        Aces {
            global: global_aces(),
            mbr: Some(mbr_aces()),
            locking_ranges: [(GLOBAL_RANGE, range_aces(Some(loaded())))].into(),
            authorities: [(USER.get(0).unwrap(), authority_aces())].into(),
        }
    }

    #[test]
    fn subset_of_current_produces_no_updates() {
        let desired = Aces { mbr: None, locking_ranges: BTreeMap::new(), authorities: BTreeMap::new(), ..aces() };
        assert_that!(plan_aces(Ssc::OpalV2, &aces(), &desired), ok(is_empty()));
    }

    #[test]
    fn missing_mbr_is_rejected() {
        let current = Aces { mbr: None, ..aces() };
        let plan = plan_aces(Ssc::OpalV2, &current, &aces());
        assert_eq!(plan, Err(AccessControlPlanError::MissingMbr));
    }

    #[test]
    fn missing_locking_range_is_rejected() {
        let current = Aces { locking_ranges: BTreeMap::new(), ..aces() };
        let plan = plan_aces(Ssc::OpalV2, &current, &aces());
        assert_eq!(plan, Err(AccessControlPlanError::MissingLockingRange { locking_range: GLOBAL_RANGE }));
    }

    #[test]
    fn missing_authority_is_rejected() {
        let current = Aces { authorities: BTreeMap::new(), ..aces() };
        let plan = plan_aces(Ssc::OpalV2, &current, &aces());
        assert_eq!(plan, Err(AccessControlPlanError::MissingAuthority { authority: USER.get(0).unwrap() }));
    }

    #[test]
    fn missing_erase_ace_is_rejected() {
        let current = Aces { locking_ranges: [(GLOBAL_RANGE, range_aces(None))].into(), ..aces() };
        let plan = plan_aces(Ssc::OpalV2, &current, &aces());
        let ace = K_AES_128_GLOBAL_RANGE_GEN_KEY;
        assert_eq!(plan, Err(AccessControlPlanError::CannotSetUnknownAce { ace }));
    }

    #[test]
    fn omitted_erase_ace_produces_no_update() {
        let desired = Aces { locking_ranges: [(GLOBAL_RANGE, range_aces(None))].into(), ..aces() };
        assert_that!(plan_aces(Ssc::OpalV2, &aces(), &desired), ok(is_empty()));
    }

    #[test]
    fn locking_range_missing_from_desired_accepted() {
        let mut current = aces();
        current.locking_ranges.insert(RANGE.get(0).unwrap(), range_aces(Some(loaded())));
        assert_that!(plan_aces(Ssc::OpalV2, &current, &aces()), ok(is_empty()));
    }

    #[rstest]
    #[case::same_loaded(loaded(), loaded(), true)]
    #[case::same_fixed(fixed_empty(), fixed_empty(), true)]
    #[case::different(loaded(), loaded_other(), false)]
    #[case::assumed_expected(assumed(), loaded(), false)]
    #[case::assumed_current(loaded(), assumed(), false)]
    #[case::assumed_both(assumed(), assumed(), false)]
    fn expr_matches(#[case] expected: AceExpr, #[case] current: AceExpr, #[case] matches: bool) {
        assert_eq!(expected.matches(&current), matches);
    }

    #[test]
    fn aces_match() {
        assert!(aces().matches(&aces()));
    }

    #[rstest]
    #[case::global(Aces { global: GlobalAces { write_data_store: loaded_other(), ..global_aces() }, ..aces() })]
    #[case::mbr(Aces { mbr: Some(MbrAces { set_done: loaded_other(), ..mbr_aces() }), ..aces() })]
    #[case::no_mbr(Aces { mbr: None, ..aces() })]
    #[case::range(Aces { locking_ranges: [(GLOBAL_RANGE, range_aces(Some(loaded_other())))].into(), ..aces() })]
    #[case::no_erase(Aces { locking_ranges: [(GLOBAL_RANGE, range_aces(None))].into(), ..aces() })]
    #[case::no_range(Aces { locking_ranges: BTreeMap::new(), ..aces() })]
    #[case::other_range(Aces { locking_ranges: [(RANGE.get(0).unwrap(), range_aces(Some(loaded())))].into(), ..aces() })]
    #[case::no_authority(Aces { authorities: BTreeMap::new(), ..aces() })]
    fn aces_do_not_match(#[case] other: Aces) {
        assert!(!aces().matches(&other));
        assert!(!other.matches(&aces()));
    }
}

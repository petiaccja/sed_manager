use std::collections::BTreeMap;

use sed_spec::{
    ace_expr,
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
}

pub fn plan_aces(
    ssc: Ssc,
    current: &Aces,
    desired: &Aces,
) -> Result<Vec<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
    let Aces { global, mbr, locking_ranges, authorities } = desired;

    let updates = [
        plan_global_aces(ssc, &current.global, global)?,
        if let (Some(current), Some(desired)) = (&current.mbr, mbr) {
            plan_mbr_aces(ssc, current, desired)?
        } else {
            vec![]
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
) -> Result<Vec<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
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

fn plan_mbr_aces(
    ssc: Ssc,
    current: &MbrAces,
    desired: &MbrAces,
) -> Result<Vec<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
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
) -> Result<Vec<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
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
            if let Some(erase_128) = erase_128 {
                plan_ace(
                    LockingRangeAces::erase_128_source(*locking_range, ssc),
                    &current.erase_128.as_ref().unwrap_or(&AceExpr::Fixed(ace_expr!())),
                    erase_128,
                )?
            } else {
                None
            },
            if let Some(erase_256) = erase_256 {
                plan_ace(
                    LockingRangeAces::erase_256_source(*locking_range, ssc),
                    &current.erase_256.as_ref().unwrap_or(&AceExpr::Fixed(ace_expr!())),
                    erase_256,
                )?
            } else {
                None
            },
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
) -> Result<Vec<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
    let mut updates = Vec::new();

    for (authority, desired) in desired {
        let Some(current) = current.get(authority) else {
            return Err(AccessControlPlanError::MissingAuthority { authority: *authority });
        };
        let AuthorityAces { set_enabled, set_common_name, set_pin } = desired;

        let locking_range_updates = [
            plan_ace(AuthorityAces::set_enabled_source(*authority, ssc), &current.set_enabled, set_enabled)?,
            plan_ace(
                AuthorityAces::set_common_name_source(*authority, ssc),
                &current.set_common_name,
                set_common_name,
            )?,
            plan_ace(AuthorityAces::set_pin_source(*authority, ssc), &current.set_pin, set_pin)?,
        ];
        updates.extend(locking_range_updates.into_iter().flatten());
    }

    Ok(updates)
}

fn plan_ace(
    source: AceSource,
    current: &AceExpr,
    desired: &AceExpr,
) -> Result<Option<(AceRef, Vec<AceOperand>)>, AccessControlPlanError> {
    match source {
        AceSource::Fixed(operands) => {
            if operands == desired.operands() || (desired.is_fixed() && desired.is_empty()) {
                Ok(None)
            } else {
                // TODO: no function currently gives as the ACE reference for fixed ACEs.
                Err(AccessControlPlanError::CannotSetFixedAce { ace: AceRef::null() })
            }
        }
        AceSource::Editable { ace, .. } => {
            if current.is_loaded() {
                Ok(Some((ace, desired.clone().into())))
            } else {
                Err(AccessControlPlanError::CannotSetUnknownAce { ace })
            }
        }
    }
}

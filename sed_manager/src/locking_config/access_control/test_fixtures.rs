//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

//! ACEs shared by the unit tests of this module.

use sed_spec::ace_expr;
use sed_spec::uid_registry::common::locking::authority::{ADMINS, USER, USERS};
use sed_spec::uid_registry::common::locking::locking::GLOBAL_RANGE;

use super::{AceExpr, Aces, AuthorityAces, GlobalAces, LockingRangeAces, MbrAces};

pub fn loaded() -> AceExpr {
    AceExpr::Loaded(ace_expr!(ADMINS))
}

pub fn loaded_other() -> AceExpr {
    AceExpr::Loaded(ace_expr!(USERS))
}

pub fn assumed() -> AceExpr {
    AceExpr::Assumed(ace_expr!(ADMINS))
}

pub fn fixed_empty() -> AceExpr {
    AceExpr::Fixed(ace_expr!())
}

pub fn global_aces() -> GlobalAces {
    GlobalAces {
        read_ace_table: loaded(),
        set_ace_expressions: fixed_empty(),
        read_authority_table: loaded(),
        read_data_store: loaded(),
        write_data_store: loaded(),
    }
}

pub fn mbr_aces() -> MbrAces {
    MbrAces { set_enable_to_dor: fixed_empty(), set_done: loaded(), upload: fixed_empty() }
}

pub fn range_aces(erase_128: Option<AceExpr>) -> LockingRangeAces {
    LockingRangeAces {
        read_start_to_active_key: loaded(),
        set_read_locked: loaded(),
        set_write_locked: loaded(),
        erase_128,
        erase_256: None,
        set_start_to_lor: fixed_empty(),
    }
}

pub fn authority_aces() -> AuthorityAces {
    AuthorityAces { set_enabled: fixed_empty(), set_common_name: fixed_empty(), set_pin: loaded() }
}

pub fn aces() -> Aces {
    Aces {
        global: global_aces(),
        mbr: Some(mbr_aces()),
        locking_ranges: [(GLOBAL_RANGE, range_aces(Some(loaded())))].into(),
        authorities: [(USER.get(0).unwrap(), authority_aces())].into(),
    }
}

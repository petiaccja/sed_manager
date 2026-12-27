//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::num::NonZero;

use sed_manager_gui_slint as ui;
use sed_packet::discovery::FeatureDescriptor;
use sed_spec::objects::{LockingRange, LockingRangeRef, SecurityProviderRef};
use sed_spec::uid_registry::common::locking::locking::GLOBAL_RANGE;
use slint::SharedString;

use crate::ui_conv::{ConversionError, FromBackend, FromBackendName, IntoBackend, IntoUi, TryFromUi, TryIntoBackend};

const INVALID_LOCKING_RANGE: LockingRangeRef = LockingRangeRef::from_half(NonZero::new(0xFFFF_FFFF).unwrap());

impl FromBackendName<&LockingRange> for ui::LockingRange {
    fn from_backend_name(
        value: &LockingRange,
        features: &[FeatureDescriptor],
        sp: Option<SecurityProviderRef>,
    ) -> Self {
        let uid = value.uid.unwrap_or(INVALID_LOCKING_RANGE);
        let end = match (value.range_start, value.range_length) {
            (Some(start), Some(length)) => Some(start.saturating_add(length)),
            _ => None,
        };
        ui::LockingRange {
            common_name: value.common_name.as_deref().into_ui(),
            name: SharedString::from_backend_name(&uid, features, sp),
            uid: ui::Uid::from_backend(&uid),
            start: value.range_start.into_ui(),
            end: end.into_ui(),
            read_lock_enabled: value.read_lock_enabled.into_ui(),
            write_lock_enabled: value.write_lock_enabled.into_ui(),
            read_locked: value.read_locked.into_ui(),
            write_locked: value.write_locked.into_ui(),
            is_global_range: uid == GLOBAL_RANGE,
        }
    }
}

impl TryFromUi<&ui::LockingRange> for LockingRange {
    type Error = ConversionError;

    fn try_from_ui(value: &ui::LockingRange) -> Result<Self, Self::Error> {
        let start = (&value.start).into_backend();
        let end = (&value.end).into_backend();
        let length = match (start, end) {
            (Some(start), Some(end)) => Some(end.saturating_sub(start)),
            _ => None,
        };
        Ok(Self {
            uid: Some((&value.uid).try_into_backend()?),
            name: None, // The name of the UI object is based on the UID, not on this field.
            common_name: (&value.common_name).into_backend(),
            range_start: if !value.is_global_range { start } else { None },
            range_length: if !value.is_global_range { length } else { None },
            read_lock_enabled: (&value.read_lock_enabled).into_backend(),
            write_lock_enabled: (&value.write_lock_enabled).into_backend(),
            read_locked: (&value.read_locked).into_backend(),
            write_locked: (&value.write_locked).into_backend(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use googletest::assert_that;
    use googletest::matchers::*;
    use sed_spec::uid_registry::common;

    use super::*;

    // A sanity check for accidentally mixing up all the booleans and the length
    // conversion logic.
    #[test]
    fn roundtrip_global_range() {
        let locking_range = LockingRange {
            uid: Some(common::locking::locking::GLOBAL_RANGE),
            common_name: Some("Global range".into()),
            range_start: None,
            range_length: None,
            read_lock_enabled: Some(true),
            write_lock_enabled: Some(false),
            read_locked: Some(false),
            write_locked: Some(true),
            ..Default::default()
        };

        let ui_locking_range = ui::LockingRange::from_backend(&locking_range);
        let roundtrip = LockingRange::try_from_ui(&ui_locking_range).unwrap();
        assert_that!(roundtrip, eq(&locking_range));
    }

    #[test]
    fn roundtrip_non_global_range() {
        let locking_range = LockingRange {
            uid: Some(common::locking::locking::RANGE.get(0).unwrap()),
            common_name: Some("Global range".into()),
            range_start: Some(1234),
            range_length: Some(5678),
            read_lock_enabled: Some(true),
            write_lock_enabled: Some(false),
            read_locked: Some(false),
            write_locked: Some(true),
            ..Default::default()
        };

        let ui_locking_range = ui::LockingRange::from_backend(&locking_range);
        let roundtrip = LockingRange::try_from_ui(&ui_locking_range).unwrap();
        assert_that!(roundtrip, eq(&locking_range));
    }
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager_gui_slint as ui;

use crate::ui_conv::{FromBackend, FromUi, IntoBackend, IntoUi};

impl FromBackend<Option<&str>> for ui::OptionalString {
    fn from_backend(value: Option<&str>) -> Self {
        match value {
            Some(value) => ui::OptionalString { is_some: true, value: value.into() },
            None => ui::OptionalString { is_some: false, value: Default::default() },
        }
    }
}

impl FromBackend<&Option<String>> for ui::OptionalString {
    fn from_backend(value: &Option<String>) -> Self {
        match value {
            Some(value) => ui::OptionalString { is_some: true, value: value.into() },
            None => ui::OptionalString { is_some: false, value: Default::default() },
        }
    }
}

impl FromUi<&ui::OptionalString> for Option<String> {
    fn from_ui(value: &ui::OptionalString) -> Self {
        match value.is_some {
            true => Some((&value.value).into()),
            false => None,
        }
    }
}

impl FromBackend<Option<bool>> for ui::OptionalBool {
    fn from_backend(value: Option<bool>) -> Self {
        match value {
            Some(value) => ui::OptionalBool { is_some: true, value },
            None => ui::OptionalBool { is_some: false, value: Default::default() },
        }
    }
}

impl FromUi<&ui::OptionalBool> for Option<bool> {
    fn from_ui(value: &ui::OptionalBool) -> Self {
        match value.is_some {
            true => Some(value.value),
            false => None,
        }
    }
}

impl FromBackend<Option<u64>> for ui::OptionalSector {
    fn from_backend(value: Option<u64>) -> Self {
        match value {
            Some(value) => ui::OptionalSector { is_some: true, value: value.into_ui() },
            None => ui::OptionalSector { is_some: false, value: Default::default() },
        }
    }
}

impl FromUi<&ui::OptionalSector> for Option<u64> {
    fn from_ui(value: &ui::OptionalSector) -> Self {
        match value.is_some {
            true => Some((&value.value).into_backend()),
            false => None,
        }
    }
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager_gui_slint as ui;

use crate::ui_conv::{FromBackend, FromUi};

impl FromBackend<u64> for ui::Sector {
    fn from_backend(value: u64) -> Self {
        ui::Sector { value: value as i64 }
    }
}

impl FromUi<&ui::Sector> for u64 {
    fn from_ui(value: &ui::Sector) -> Self {
        value.value.max(0) as u64
    }
}

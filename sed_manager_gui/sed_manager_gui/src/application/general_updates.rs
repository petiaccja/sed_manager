//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::fmt::Display;

use sed_manager_gui_slint as ui;
use slint::ToSharedString as _;
use tracing::{error, instrument};

use crate::command_::GeneralUpdateContext;

//------------------------------------------------------------------------------
// Device scan status
//------------------------------------------------------------------------------

#[instrument(skip(ctx))]
pub fn set_scan_outcome(ctx: GeneralUpdateContext<'_>, outcome: ui::Outcome) {
    ctx.window().set_scan_outcome(outcome);
}

//------------------------------------------------------------------------------
// Toasts
//------------------------------------------------------------------------------

#[instrument(skip_all, fields(%title, %message))]
pub fn toast_success(ctx: GeneralUpdateContext<'_>, title: impl Display, message: impl Display) {
    toast(ctx, ui::ToastLevel::Success, title, message);
}

#[instrument(skip_all, fields(%title, %message))]
pub fn toast_info(ctx: GeneralUpdateContext<'_>, title: impl Display, message: impl Display) {
    toast(ctx, ui::ToastLevel::Info, title, message);
}

#[instrument(skip_all, fields(%title, %message))]
pub fn toast_warning(ctx: GeneralUpdateContext<'_>, title: impl Display, message: impl Display) {
    toast(ctx, ui::ToastLevel::Warning, title, message);
}

pub fn toast_error(ctx: GeneralUpdateContext<'_>, title: impl Display, message: impl Display) {
    // Emitted outside of any span of its own, so that the error lands on the
    // span of the user action and marks it as failed.
    error!(%title, error = %message);
    toast(ctx, ui::ToastLevel::Error, title, message);
}

fn toast(ctx: GeneralUpdateContext<'_>, level: ui::ToastLevel, title: impl Display, message: impl Display) {
    ctx.toast(ui::Toast { level, title: title.to_shared_string(), message: message.to_shared_string() });
}

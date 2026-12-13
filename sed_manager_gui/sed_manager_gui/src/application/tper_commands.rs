//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use slint::ToSharedString as _;
use tracing::instrument;

use sed_manager_gui_slint as ui;

use crate::application::device_updates::{set_discovery, set_discovery_status, set_stack_state};
use crate::application::general_updates::{toast_error, toast_success};
use crate::command_::TperContext;

#[instrument(skip(ctx))]
pub async fn discover(ctx: TperContext<'_>) {
    let result = ctx.device().discover().await;
    match result {
        Ok(discovery) => ctx.update_device(move |ctx| set_discovery(ctx, discovery)).await,
        Err(err) => {
            let status = ui::Status { message: err.to_shared_string(), outcome: ui::Outcome::Error };
            ctx.update_device(move |ctx| set_discovery_status(ctx, status)).await
        }
    }
}

#[instrument(skip(ctx))]
pub async fn get_stack_state(ctx: TperContext<'_>, silent: bool) {
    let com_id = ctx.device().com_id().ok();
    let com_id_ext = ctx.device().com_id_ext().ok();
    let maybe_state = ctx.device().query_com_id_state().await;
    if !silent {
        match maybe_state.clone() {
            Ok(_) => ctx.update_general(|ctx| toast_success(ctx, "Stack state updated", "")).await,
            Err(err) => ctx.update_general(move |ctx| toast_error(ctx, "Failed to update stack state", err)).await,
        }
    }
    ctx.update_device(move |ctx| set_stack_state(ctx, com_id, com_id_ext, maybe_state.ok())).await;
}

#[instrument(skip(ctx))]
pub async fn reset_stack(ctx: TperContext<'_>) {
    match ctx.device().stack_reset().await {
        Ok(_) => ctx.update_general(|ctx| toast_success(ctx, "Stack has been reset", "")).await,
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, "Failed to reset stack", err)).await,
    }
}

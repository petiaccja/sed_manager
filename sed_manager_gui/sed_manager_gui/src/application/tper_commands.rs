//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use slint::ToSharedString as _;
use tracing::instrument;

use sed_manager_gui_slint as ui;

use crate::application::device_updates::{
    set_discovery, set_discovery_status, set_secondary_session_active, set_stack_state,
};
use crate::application::general_updates::{toast_error, toast_success};
use crate::command_::TperContext;

pub const GET_STACK_STATE_SUCCESS: &str = "Stack state updated";
pub const GET_STACK_STATE_FAIL: &str = "Failed to update stack state";
pub const RESET_STACK_SUCCESS: &str = "Stack has been reset";
pub const RESET_STACK_FAIL: &str = "Failed to reset stack";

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
            Ok(_) => ctx.update_general(|ctx| toast_success(ctx, GET_STACK_STATE_SUCCESS, "")).await,
            Err(err) => ctx.update_general(move |ctx| toast_error(ctx, GET_STACK_STATE_FAIL, err)).await,
        }
    }
    ctx.update_device(move |ctx| set_stack_state(ctx, com_id, com_id_ext, maybe_state.ok())).await;
}

#[instrument(skip(ctx))]
pub async fn reset_stack(ctx: TperContext<'_>) {
    match ctx.device().stack_reset().await {
        Ok(_) => {
            // Successful stack resets abort all sessions on the ComID.
            ctx.update_device(|ctx| set_secondary_session_active(ctx, false)).await;
            ctx.update_general(|ctx| toast_success(ctx, RESET_STACK_SUCCESS, "")).await;
        }
        Err(err) => ctx.update_general(|ctx| toast_error(ctx, RESET_STACK_FAIL, err)).await,
    }
}

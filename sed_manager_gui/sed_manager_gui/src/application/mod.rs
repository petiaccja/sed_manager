//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::cell::RefCell;
use std::fmt::Display;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use sed_async::LocalRuntime;
use sed_manager::{Host, LockingConfigSession, SetupSession};
use sed_manager_gui_slint as ui;
use sed_packet::MaxBytes;
use sed_spec::objects::{AuthorityRef, LockingRangeRef, MbrControl, SecurityProviderRef};
use slint::{ComponentHandle, Model as _, ModelRc};
use tracing::{Instrument as _, Span, info_span, warn};

use crate::Error;
use crate::algorithm::sector_lib;
use crate::application::cancellation::CancellableSet;
use crate::application::device_list_commands::{SCAN_DEVICES_FAIL, close_device, scan_devices};
use crate::application::general_updates::toast_error;
use crate::application::locking_session_commands::{
    CHANGE_LOCKING_PASSWORD_FAIL, COMMIT_AUTHORITIES_FAIL, COMMIT_LOCKING_RANGES_FAIL, COMMIT_MBR_CONTROL_FAIL,
    ERASE_LOCKING_RANGE_FAIL, LOGIN_FAIL, LOGOUT_FAIL, WRITE_MBR_FAIL, change_locking_password, commit_authorities,
    commit_locking_ranges, commit_mbr_control, erase_locking_range, login, logout, write_mbr,
};
use crate::application::setup_session_commands::{
    ACTIVATE_SECONDARY_SP_FAIL, CHANGE_PASSWORD_FAIL, LIST_ADMIN_AUTHORITIES_FAIL, REVERT_DEVICE_FAIL,
    TAKE_OWNERSHIP_FAIL, activate_secondary_sp, change_password, list_admin_authorities, list_secondary_sp_authorities,
    list_secondary_sp_authorities_fail, revert_device, take_ownership,
};
use crate::application::tper_commands::{GET_STACK_STATE_FAIL, RESET_STACK_FAIL, get_stack_state, reset_stack};
use crate::associative_model::AssociativeModel;
use crate::command::{
    Command, CommandExecutor, CommandTx, DeviceListContext, SessionContext, TperContext, Update, UpdateExecutor,
    UpdateTx,
};
use crate::diff_model::{self, DiffModel};
use crate::error::InputError;
use crate::session::Session;
use crate::toast::ToastQueue;
use crate::ui_conv::{ConversionError, FromUi as _, TryFromUi};

mod cancellation;
pub mod device_list_commands;
mod device_list_updates;
mod device_updates;
mod general_updates;
pub mod locking_session_commands;
pub mod setup_session_commands;
pub mod tper_commands;

/// Create the application. The [`UpdateLoop`] must run on the UI thread, while
/// the [`CommandLoop`] can be sent to any thread that runs a [`LocalRuntime`].
pub fn create_application(host: Host, main_window: ui::MainWindow) -> (CommandLoop, UpdateLoop, CommandTx) {
    let (update_tx, update_rx) = async_channel::unbounded();
    let toast_queue = ToastQueue::new(main_window.clone_strong());
    let command_executor = CommandExecutor::new(host, update_tx.clone());
    let command_tx = command_executor.sender();
    let update_executor = UpdateExecutor::new(main_window.as_weak(), toast_queue, update_rx, command_tx.clone());
    let device_list = update_executor.device_list();
    main_window.set_devices(update_executor.sorted_device_list_model());
    let dispatcher = Dispatcher { command_tx: command_tx.clone(), update_tx, device_list };

    register_callbacks(&main_window, dispatcher);

    (CommandLoop { executor: command_executor }, UpdateLoop { executor: update_executor }, command_tx)
}

pub struct CommandLoop {
    executor: CommandExecutor,
}

impl CommandLoop {
    /// Run the command loop until it is cancelled. Must be polled by `runtime`.
    pub async fn run(self, runtime: Rc<dyn LocalRuntime>) {
        self.executor.execute_commands(runtime).await;
    }
}

pub struct UpdateLoop {
    executor: UpdateExecutor,
}

impl UpdateLoop {
    pub async fn run(self) {
        self.executor.execute_updates().await;
    }
}

fn register_callbacks(main_window: &ui::MainWindow, dispatcher: Dispatcher) {
    register_algorithm_callbacks(main_window);
    register_device_list_commands(main_window, &dispatcher);
    register_tper_callbacks(main_window, &dispatcher);
    register_setup_session_callbacks(main_window, &dispatcher);
    register_locking_session_callbacks(main_window, dispatcher);
}

fn register_algorithm_callbacks(main_window: &ui::MainWindow) {
    main_window.global::<ui::LockingRangeLib>().on_is_any_dirty(diff_model::is_any_dirty);
    main_window.global::<ui::LockingRangeLib>().on_is_individual_dirty(diff_model::is_individual_dirty);
    main_window.global::<ui::LockingRangeLib>().on_discard(diff_model::discard);

    main_window.global::<ui::AuthorityLib>().on_is_any_dirty(diff_model::is_any_dirty);
    main_window.global::<ui::AuthorityLib>().on_is_individual_dirty(diff_model::is_individual_dirty);
    main_window.global::<ui::AuthorityLib>().on_discard(diff_model::discard);

    main_window.global::<ui::AccessControlLib>().on_is_any_dirty(|access_control| {
        diff_model::is_any_dirty(access_control.locking_range_accesses)
            || diff_model::is_any_dirty(access_control.global_accesses)
            || diff_model::is_any_dirty(access_control.mbr_accesses)
    });
    main_window.global::<ui::AccessControlLib>().on_discard(|access_control| {
        diff_model::discard(access_control.locking_range_accesses)
            && diff_model::discard(access_control.global_accesses)
            && diff_model::discard(access_control.mbr_accesses)
    });

    main_window.global::<ui::SectorLib>().on_to_string(sector_lib::to_string);
    main_window.global::<ui::SectorLib>().on_is_valid(sector_lib::is_valid);
    main_window.global::<ui::SectorLib>().on_parse(sector_lib::parse);
    main_window.global::<ui::SectorLib>().on_align(sector_lib::align);
}

fn register_device_list_commands(main_window: &ui::MainWindow, dispatcher: &Dispatcher) {
    let commands = main_window.global::<ui::DeviceListCommands>();

    {
        let dispatcher = dispatcher.clone();
        commands.on_scan_devices(move || {
            let _span = info_span!("on_scan_devices").entered();
            dispatcher.dispatch(SCAN_DEVICES_FAIL, || {
                Ok(Command::device_list(async move |ctx: DeviceListContext<'_>| scan_devices(ctx, false).await))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_close_device(move |path| {
            let _span = info_span!("on_close_device", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch("", || {
                Ok(Command::device_list(async move |ctx: DeviceListContext<'_>| close_device(ctx, path).await))
            });
        });
    }
}

fn register_tper_callbacks(main_window: &ui::MainWindow, dispatcher: &Dispatcher) {
    let commands = main_window.global::<ui::TperCommands>();

    {
        let dispatcher = dispatcher.clone();
        commands.on_get_stack_state(move |path| {
            let _span = info_span!("on_get_stack_state", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(GET_STACK_STATE_FAIL, || {
                Ok(Command::tper(path, async move |ctx: TperContext<'_>| get_stack_state(ctx, false).await))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_reset_stack(move |path| {
            let _span = info_span!("on_reset_stack", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(RESET_STACK_FAIL, || {
                Ok(Command::tper(path, async move |ctx: TperContext<'_>| reset_stack(ctx).await))
            });
        });
    }
}

fn register_setup_session_callbacks(main_window: &ui::MainWindow, dispatcher: &Dispatcher) {
    let commands = main_window.global::<ui::SetupCommands>();

    {
        let dispatcher = dispatcher.clone();
        commands.on_take_ownership(move |path, password| {
            let _span = info_span!("on_take_ownership", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(TAKE_OWNERSHIP_FAIL, || {
                let password = convert_password(&password)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    take_ownership(ctx, password).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_activate_secondary_sp(move |path, password| {
            let _span = info_span!("on_activate_secondary_sp", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(ACTIVATE_SECONDARY_SP_FAIL, || {
                let password = convert_password(&password)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    activate_secondary_sp(ctx, password).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_change_password(move |path, sp, authority, current_password, new_password| {
            let _span = info_span!("on_change_password", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(CHANGE_PASSWORD_FAIL, || {
                let current_password = convert_password(&current_password)?;
                let new_password = convert_password(&new_password)?;
                let sp = SecurityProviderRef::try_from_ui(&sp)?;
                let authority = AuthorityRef::try_from_ui(&authority)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    change_password(ctx, sp, authority, current_password, new_password).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_list_admin_authorities(move |path, silent| {
            let _span = info_span!("on_list_admin_authorities", %path, silent).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(LIST_ADMIN_AUTHORITIES_FAIL, || {
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    list_admin_authorities(ctx, silent).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_list_secondary_sp_authorities(move |path, silent| {
            let _span = info_span!("on_list_secondary_sp_authorities", %path, silent).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(list_secondary_sp_authorities_fail(None), || {
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    list_secondary_sp_authorities(ctx, silent).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_revert_device(move |path, scope, authority, password| {
            let _span = info_span!("on_revert_device", %path, ?scope, ?authority).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(REVERT_DEVICE_FAIL, || {
                let password = convert_password(&password)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, SetupSession>| {
                    revert_device(ctx, scope, authority, password).await
                }))
            });
        });
    }
}

fn register_locking_session_callbacks(main_window: &ui::MainWindow, dispatcher: Dispatcher) {
    let commands = main_window.global::<ui::LockingCommands>();

    {
        let dispatcher = dispatcher.clone();
        commands.on_login(move |path, authority, password| {
            let _span = info_span!("on_login", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(LOGIN_FAIL, || {
                let password = convert_password(&password)?;
                let authority = AuthorityRef::try_from_ui(&authority)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, Session>| {
                    login(ctx, authority, password).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_commit_locking_ranges(move |path| {
            let _span = info_span!("on_commit_locking_ranges", %path).entered();
            let path = PathBuf::from(String::from(path));
            let Some(device) = dispatcher.device_list.borrow().get(&path) else {
                warn!(reason = "device not found by path", path = %path.to_string_lossy(), "command_skipped");
                return;
            };
            dispatcher.dispatch(COMMIT_LOCKING_RANGES_FAIL, || {
                let (committed, desired) = convert_diff_model(device.secondary_sp.locking_ranges.clone())?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    commit_locking_ranges(ctx, committed, desired).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_commit_authorities(move |path| {
            let _span = info_span!("on_commit_authorities", %path).entered();
            let path = PathBuf::from(String::from(path));
            let Some(device) = dispatcher.device_list.borrow().get(&path) else {
                warn!(reason = "device not found by path", path = %path.to_string_lossy(), "command_skipped");
                return;
            };
            dispatcher.dispatch(COMMIT_AUTHORITIES_FAIL, || {
                let (committed, desired) = convert_diff_model(device.secondary_sp.authorities.clone())?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    commit_authorities(ctx, committed, desired).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_change_locking_password(move |path, authority, password| {
            let _span = info_span!("on_change_locking_password", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(CHANGE_LOCKING_PASSWORD_FAIL, || {
                let new_password = convert_password(&password)?;
                let authority = AuthorityRef::try_from_ui(&authority)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    change_locking_password(ctx, authority, new_password).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_commit_mbr_control(move |path| {
            let _span = info_span!("on_commit_mbr_control", %path).entered();
            let path = PathBuf::from(String::from(path));
            let Some(device) = dispatcher.device_list.borrow().get(&path) else {
                warn!(reason = "device not found by path", path = %path.to_string_lossy(), "command_skipped");
                return;
            };
            dispatcher.dispatch(COMMIT_MBR_CONTROL_FAIL, || {
                let mbr_control = MbrControl::from_ui(&device.secondary_sp.mbr);
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    commit_mbr_control(ctx, mbr_control).await
                }))
            });
        });
    }

    let mbr_cancellation = Arc::new(CancellableSet::new());

    {
        let dispatcher = dispatcher.clone();
        let mbr_cancellation = mbr_cancellation.clone();
        commands.on_write_mbr(move |path, image_path| {
            let _span = info_span!("on_write_mbr", %path).entered();
            let path = PathBuf::from(String::from(path));
            let Some(token) = mbr_cancellation.clone().get_token(path.clone()) else {
                warn!(reason = "MBR write already in progress", path = %path.to_string_lossy(), "command_skipped");
                return;
            };
            let image_path = PathBuf::from(String::from(image_path));
            dispatcher.dispatch(WRITE_MBR_FAIL, || {
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    write_mbr(ctx, image_path, token).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        let mbr_cancellation = mbr_cancellation.clone();
        commands.on_pick_and_write_mbr(move |path| {
            let span = info_span!("on_pick_and_write_mbr", %path);
            let path = PathBuf::from(String::from(path));
            let Some(token) = mbr_cancellation.clone().get_token(path.clone()) else {
                warn!(reason = "MBR write already in progress", path = %path.to_string_lossy(), "command_skipped");
                return;
            };
            let dispatcher = dispatcher.clone();
            // The picker is asynchronous, so the root span must be carried over to where the command is dispatched.
            let _: Result<_, _> = slint::spawn_local(
                async move {
                    let file = rfd::AsyncFileDialog::new()
                        .add_filter("Disk images", &["iso", "img", "bin", "raw", "dd"])
                        .add_filter("All files", &["*"])
                        .pick_file()
                        .await;
                    if let Some(file) = file {
                        let image_path = file.path().to_owned();
                        dispatcher.dispatch(WRITE_MBR_FAIL, || {
                            Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                                write_mbr(ctx, image_path, token).await
                            }))
                        });
                    }
                }
                .instrument(span),
            );
        });
    }

    {
        let mbr_cancellation = mbr_cancellation.clone();
        commands.on_cancel_mbr_write(move |path| {
            let _span = info_span!("on_cancel_mbr_write", %path).entered();
            let path = PathBuf::from(String::from(path));
            mbr_cancellation.cancel(&path);
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_erase_locking_range(move |path, locking_range| {
            let _span = info_span!("on_erase_locking_range", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(ERASE_LOCKING_RANGE_FAIL, || {
                let locking_range = LockingRangeRef::try_from_ui(&locking_range)?;
                Ok(Command::session(path, async move |ctx: SessionContext<'_, LockingConfigSession>| {
                    erase_locking_range(ctx, locking_range).await
                }))
            });
        });
    }

    {
        let dispatcher = dispatcher.clone();
        commands.on_logout(move |path| {
            let _span = info_span!("on_logout", %path).entered();
            let path = PathBuf::from(String::from(path));
            dispatcher.dispatch(LOGOUT_FAIL, || {
                Ok(Command::session(path, async move |ctx: SessionContext<'_, Session>| logout(ctx).await))
            });
        });
    }
}

#[derive(Clone)]
struct Dispatcher {
    command_tx: CommandTx,
    update_tx: UpdateTx,
    device_list: Rc<RefCell<AssociativeModel<PathBuf, ui::Device>>>,
}

impl Dispatcher {
    fn dispatch(&self, error_title: impl Display, callback: impl FnOnce() -> Result<Command, Error>) {
        let span = Span::current();
        match callback() {
            Ok(command) => {
                let _: Result<_, _> = self.command_tx.try_send((span, command));
            }
            Err(error) => {
                let error_title = error_title.to_string();
                let update = Update::general(|ctx| toast_error(ctx, error_title, error));
                let _ = self.update_tx.try_send((span, update));
            }
        }
    }
}

fn convert_password(password: &str) -> Result<MaxBytes<32>, Error> {
    let bytes = password.as_bytes();
    bytes
        .try_into()
        .map_err(|_| InputError::PasswordTooLong { limit: 32, provided: bytes.len() }.into())
}

fn convert_diff_model<UiObject, BackendObject>(
    diff_model: ModelRc<UiObject>,
) -> Result<(Option<Vec<BackendObject>>, Vec<BackendObject>), ConversionError>
where
    UiObject: 'static,
    BackendObject: for<'a> TryFromUi<&'a UiObject, Error = ConversionError>,
{
    let committed = diff_model.as_any().downcast_ref::<DiffModel<UiObject>>().map(|diff_model| diff_model.committed());
    let committed = committed
        .map(|committed| committed.iter().map(BackendObject::try_from_ui).collect::<Result<Vec<_>, _>>())
        .transpose();
    let desired = diff_model.iter().map(|range| BackendObject::try_from_ui(&range)).collect::<Result<Vec<_>, _>>();

    Ok((committed?, desired?))
}

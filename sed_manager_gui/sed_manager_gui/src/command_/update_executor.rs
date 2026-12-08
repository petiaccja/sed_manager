//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::{path::PathBuf, rc::Rc};

use sed_manager_gui_slint as ui;
use slint::{ModelExt as _, ModelRc, SharedString};
use tracing::warn;

use crate::associative_model::AssociativeModel;
use crate::command_::command::CommandTx;
use crate::command_::update::{UpdateContext, UpdateRx};
use crate::toast::ToastQueue;

use super::update::Update;

pub struct UpdateExecutor {
    device_list: AssociativeModel<PathBuf, ui::Device>,
    toast_queue: Rc<ToastQueue>,
    update_rx: UpdateRx,
    command_tx: CommandTx,
}

impl UpdateExecutor {
    pub fn new(toast_queue: Rc<ToastQueue>, update_rx: UpdateRx, command_tx: CommandTx) -> Self {
        Self { device_list: AssociativeModel::new(), toast_queue, update_rx, command_tx }
    }

    pub fn model(&self) -> ModelRc<ui::Device> {
        fn key(identity: &ui::Identity) -> (bool, &SharedString, &SharedString) {
            (!identity.security_commands, &identity.name, &identity.serial)
        }

        let model = self.device_list.inner();
        let sorted_model = model.sort_by(|lhs, rhs| key(&lhs.identity).cmp(&key(&rhs.identity)));
        Rc::from(sorted_model).into()
    }

    pub async fn execute_updates(self) {
        let Self { mut device_list, toast_queue, update_rx, command_tx } = self;

        while let Ok(update) = update_rx.recv().await {
            let mut ctx = UpdateContext::new(toast_queue.clone());
            match update {
                Update::General(span, update) => span.in_scope(|| update(&mut ctx)),
                Update::DeviceList(span, update) => span.in_scope(|| update(&mut ctx, &mut device_list)),
                Update::Device(span, path, update) => span.in_scope(|| {
                    if let Some(mut device) = device_list.get(&path) {
                        update(&mut ctx, &mut device, None);
                        device_list.set(&path, device);
                    } else {
                        warn!(path = %path.to_string_lossy(), "device_removed");
                    }
                }),
            }
            for command in ctx.into_enqueued() {
                let _: Result<_, _> = command_tx.try_send(command);
            }
        }
    }
}

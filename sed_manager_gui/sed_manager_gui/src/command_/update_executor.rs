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
use crate::command_::update::{DeviceListUpdateContext, DeviceUpdateContext, GeneralUpdateContext, Update, UpdateRx};
use crate::toast::ToastQueue;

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
            match update {
                Update::General(span, update) => span.in_scope(|| {
                    update(GeneralUpdateContext::new(&toast_queue, &command_tx));
                }),
                Update::DeviceList(span, update) => span.in_scope(|| {
                    update(DeviceListUpdateContext::new(&mut device_list, &toast_queue, &command_tx));
                }),
                Update::Device(span, path, update) => span.in_scope(|| {
                    if let Some(mut device) = device_list.get(&path) {
                        update(DeviceUpdateContext::new(&path, &mut device, None, &toast_queue, &command_tx));
                        device_list.set(&path, device);
                    } else {
                        warn!(path = %path.to_string_lossy(), "device_removed");
                    }
                }),
            }
        }
    }
}

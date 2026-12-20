//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use slint::{ModelExt as _, ModelRc, SharedString};
use tracing::warn;

use crate::associative_model::AssociativeModel;
use crate::command::commands::CommandTx;
use crate::command::update::{DeviceListUpdateContext, DeviceUpdateContext, GeneralUpdateContext, Update, UpdateRx};
use crate::toast::ToastQueue;

pub struct UpdateExecutor {
    device_list: Rc<RefCell<AssociativeModel<PathBuf, ui::Device>>>,
    device_specs: HashMap<PathBuf, Option<DeviceSpec>>,
    window: slint::Weak<ui::MainWindow>,
    toast_queue: Rc<ToastQueue>,
    update_rx: UpdateRx,
    command_tx: CommandTx,
}

impl UpdateExecutor {
    pub fn new(
        window: slint::Weak<ui::MainWindow>,
        toast_queue: Rc<ToastQueue>,
        update_rx: UpdateRx,
        command_tx: CommandTx,
    ) -> Self {
        Self {
            device_list: Rc::new(RefCell::new(AssociativeModel::new())),
            device_specs: HashMap::new(),
            window,
            toast_queue,
            update_rx,
            command_tx,
        }
    }

    pub fn device_list(&self) -> Rc<RefCell<AssociativeModel<PathBuf, ui::Device>>> {
        self.device_list.clone()
    }

    pub fn sorted_device_list_model(&self) -> ModelRc<ui::Device> {
        fn key(identity: &ui::Identity) -> (bool, &SharedString, &SharedString) {
            (!identity.security_commands, &identity.name, &identity.serial)
        }

        let model = self.device_list.borrow().inner();
        let sorted_model = model.sort_by(|lhs, rhs| key(&lhs.identity).cmp(&key(&rhs.identity)));
        Rc::from(sorted_model).into()
    }

    pub async fn execute_updates(self) {
        let Self { device_list, mut device_specs, window, toast_queue, update_rx, command_tx } = self;

        while let Ok((span, update)) = update_rx.recv().await {
            match update {
                Update::General(update) => span.in_scope(|| {
                    if let Some(window) = window.upgrade() {
                        update(GeneralUpdateContext::new(&window, &toast_queue, &command_tx, &span));
                    }
                }),
                Update::DeviceList(update) => span.in_scope(|| {
                    update(DeviceListUpdateContext::new(
                        &mut device_list.borrow_mut(),
                        &mut device_specs,
                        &toast_queue,
                        &command_tx,
                        &span,
                    ));
                }),
                Update::Device(path, update) => span.in_scope(|| {
                    let maybe_device = device_list.borrow().get(&path);
                    if let Some(mut device) = maybe_device {
                        let spec = device_specs.get(&path).and_then(Option::as_ref);
                        let ctx = DeviceUpdateContext::new(&path, &mut device, spec, &toast_queue, &command_tx, &span);
                        update(ctx);
                        device_list.borrow().set(&path, device);
                    } else {
                        warn!(path = %path.to_string_lossy(), "device_removed");
                    }
                }),
            }
        }
    }
}

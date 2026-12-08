//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::fmt::Display;
use std::path::PathBuf;
use std::rc::Rc;

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use slint::ToSharedString;
use tracing::Span;

use crate::associative_model::AssociativeModel;
use crate::command_::Command;
use crate::toast::ToastQueue;

//------------------------------------------------------------------------------
// Update classes
//------------------------------------------------------------------------------

/// An update to the UI state of a single device.
pub type GeneralUpdate = Box<dyn FnOnce(&mut UpdateContext) + Send>;

/// An update to the UI's list of devices (e.g. adding or removing rows).
pub type DeviceListUpdate = Box<dyn FnOnce(&mut UpdateContext, &mut AssociativeModel<PathBuf, ui::Device>) + Send>;

/// An update to the UI state of a single device.
pub type DeviceUpdate = Box<dyn FnOnce(&mut UpdateContext, &mut ui::Device, Option<&DeviceSpec>) + Send>;

pub enum Update {
    General(Span, GeneralUpdate),
    DeviceList(Span, DeviceListUpdate),
    Device(Span, PathBuf, DeviceUpdate),
}

pub type UpdateTx = async_channel::Sender<Update>;
pub type UpdateRx = async_channel::Receiver<Update>;

impl Update {
    pub fn general(update: impl FnOnce(&mut UpdateContext) + Send + 'static) -> Self {
        Self::General(Span::current(), Box::new(update))
    }

    pub fn device_list(
        update: impl FnOnce(&mut UpdateContext, &mut AssociativeModel<PathBuf, ui::Device>) + Send + 'static,
    ) -> Self {
        Self::DeviceList(Span::current(), Box::new(update))
    }

    pub fn device(
        path: impl Into<PathBuf>,
        update: impl FnOnce(&mut UpdateContext, &mut ui::Device, Option<&DeviceSpec>) + Send + 'static,
    ) -> Self {
        Self::Device(Span::current(), path.into(), Box::new(update))
    }
}

//------------------------------------------------------------------------------
// Update context
//------------------------------------------------------------------------------

pub struct UpdateContext {
    toast_queue: Rc<ToastQueue>,
    enqueued: Vec<Command>,
}

impl UpdateContext {
    pub fn new(toast_queue: Rc<ToastQueue>) -> Self {
        Self { toast_queue, enqueued: Vec::new() }
    }

    /// The commands enqueued while applying the update. The caller submits
    /// them to the executor after the update is applied.
    pub fn into_enqueued(self) -> Vec<Command> {
        self.enqueued
    }

    pub fn success(&self, title: impl Display, message: impl Display) {
        self.toast_queue.success(title, message);
    }

    pub fn warning(&self, title: impl Display, message: impl Display) {
        self.toast_queue.warning(title, message);
    }

    pub fn error(&self, title: impl Display, message: impl Display) {
        self.toast_queue.error(title, message);
    }

    pub fn toast(&self, title: impl Display, message: impl Display, level: ui::ToastLevel) {
        self.toast_queue.push(ui::Toast {
            level,
            message: message.to_shared_string(),
            title: title.to_shared_string(),
        });
    }

    pub fn enqueue(&mut self, command: Command) {
        self.enqueued.push(command);
    }
}

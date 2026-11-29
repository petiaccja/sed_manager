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

use crate::application::command::Command;
use crate::associative_model::AssociativeModel;
use crate::toast::ToastQueue;

//------------------------------------------------------------------------------
// Update classes
//------------------------------------------------------------------------------

/// An update to the UI state of a single device.
pub trait UpdateGeneral {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext);
}

/// An update to the UI state of a single device.
pub trait UpdateDevice {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, device: &mut ui::Device, spec: Option<&DeviceSpec>);
}

/// An update to the UI's list of devices (e.g. adding or removing rows).
pub trait UpdateDeviceList {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>);
}

pub enum Update {
    DeviceList(Box<dyn UpdateDeviceList + Send>),
    Device(PathBuf, Box<dyn UpdateDevice + Send>),
    General(Box<dyn UpdateGeneral + Send>),
}

pub type UpdateTx = async_channel::Sender<Update>;
pub type UpdateRx = async_channel::Receiver<Update>;

impl Update {
    pub fn device_list(update: impl UpdateDeviceList + Send + 'static) -> Self {
        Self::DeviceList(Box::new(update))
    }

    pub fn device(path: impl Into<PathBuf>, update: impl UpdateDevice + Send + 'static) -> Self {
        Self::Device(path.into(), Box::new(update))
    }

    pub fn general(update: impl UpdateGeneral + Send + 'static) -> Self {
        Self::General(Box::new(update))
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

//------------------------------------------------------------------------------
// Toasts
//------------------------------------------------------------------------------

pub struct Toast<Title: Display, Message: Display> {
    title: Title,
    message: Message,
    level: ui::ToastLevel,
}

impl<Title: Display, Message: Display> Toast<Title, Message> {
    pub fn success(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Success }
    }

    pub fn warning(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Warning }
    }

    pub fn error(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Error }
    }
}

impl<Title: Display, Message: Display> UpdateGeneral for Toast<Title, Message> {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext) {
        ctx.toast(self.title, self.message, self.level);
    }
}

impl<Title, Message> Into<Update> for Toast<Title, Message>
where
    Title: Display + Send + 'static,
    Message: Display + Send + 'static,
{
    fn into(self) -> Update {
        Update::general(self)
    }
}

//------------------------------------------------------------------------------
// Follow-up commands
//------------------------------------------------------------------------------

pub struct NextCommand {
    pub command: Command,
}

impl UpdateGeneral for NextCommand {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext) {
        ctx.enqueue(self.command)
    }
}

impl Into<Update> for NextCommand {
    fn into(self) -> Update {
        Update::general(self)
    }
}

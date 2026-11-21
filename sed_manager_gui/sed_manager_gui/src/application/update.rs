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
use crate::application::command::{DeviceListCommand, SessionCommand, TperCommand};
use crate::associative_model::AssociativeModel;
use crate::toast::ToastQueue;

//------------------------------------------------------------------------------
// Update classes
//------------------------------------------------------------------------------

/// An update to the UI state of a single device.
pub trait UpdateDevice {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, device: &mut ui::Device, device_spec: Option<&DeviceSpec>);

    fn boxed(self) -> Box<dyn UpdateDevice + Send + 'static>
    where
        Self: Sized + Send + 'static,
    {
        Box::new(self) as _
    }
}

/// An update to the UI's list of devices (e.g. adding or removing rows).
pub trait UpdateDeviceList {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>);

    fn boxed(self) -> Box<dyn UpdateDeviceList + Send + 'static>
    where
        Self: Sized + Send + 'static,
    {
        Box::new(self) as _
    }
}

pub enum Update {
    DeviceList(Box<dyn UpdateDeviceList + Send>),
    Device(PathBuf, Box<dyn UpdateDevice + Send>),
}

pub type UpdateTx = async_channel::Sender<Update>;
pub type UpdateRx = async_channel::Receiver<Update>;

/// Sends updates for a specific device.
#[derive(Clone)]
pub struct DeviceUpdateTx {
    path: PathBuf,
    update_tx: UpdateTx,
}

impl DeviceUpdateTx {
    pub fn new(path: PathBuf, update_tx: UpdateTx) -> Self {
        Self { path, update_tx }
    }

    pub async fn send(&self, update: Box<dyn UpdateDevice + Send>) {
        let _: Result<_, _> = self.update_tx.send(Update::Device(self.path.clone(), update)).await;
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

    pub fn enqueue_device_list(&mut self, command: impl DeviceListCommand) {
        self.enqueued.push(Command::device_list(command));
    }

    pub fn enqueue_tper(&mut self, device: PathBuf, command: impl TperCommand) {
        self.enqueued.push(Command::tper(device, command));
    }

    pub fn enqueue_session(&mut self, device: PathBuf, command: impl SessionCommand) {
        self.enqueued.push(Command::session(device, command));
    }
}

//------------------------------------------------------------------------------
// Reusable updates
//------------------------------------------------------------------------------

pub struct Toast<Title: Display, Message: Display> {
    title: Title,
    message: Message,
    level: ui::ToastLevel,
}

impl<Title: Display, Message: Display> Toast<Title, Message> {
    pub fn success(&self, title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Success }
    }

    pub fn warning(&self, title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Warning }
    }

    pub fn error(&self, title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Error }
    }
}

impl<Title: Display, Message: Display> UpdateDevice for Toast<Title, Message> {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, _: &mut ui::Device, _: Option<&DeviceSpec>) {
        ctx.toast(self.title, self.message, self.level);
    }
}

impl<Title: Display, Message: Display> UpdateDeviceList for Toast<Title, Message> {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, _: &mut AssociativeModel<PathBuf, ui::Device>) {
        ctx.toast(self.title, self.message, self.level);
    }
}

pub struct Chained<First, Second> {
    pub first: First,
    pub second: Second,
}

impl<First, Second> UpdateDevice for Chained<First, Second>
where
    First: UpdateDevice + Send + 'static,
    Second: UpdateDevice + Send + 'static,
{
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, device: &mut ui::Device, device_spec: Option<&DeviceSpec>) {
        let Self { first, second } = *self;
        first.boxed().apply(ctx, device, device_spec);
        second.boxed().apply(ctx, device, device_spec);
    }
}

impl<First, Second> UpdateDeviceList for Chained<First, Second>
where
    First: UpdateDeviceList + Send + 'static,
    Second: UpdateDeviceList + Send + 'static,
{
    fn apply(self: Box<Self>, ctx: &mut UpdateContext, devices: &mut AssociativeModel<PathBuf, ui::Device>) {
        let Self { first, second } = *self;
        first.boxed().apply(ctx, devices);
        second.boxed().apply(ctx, devices);
    }
}

pub trait Chain: Sized {
    fn chain<Next>(self, next: Next) -> Chained<Self, Next>;
}

impl<T> Chain for T {
    fn chain<Next>(self, next: Next) -> Chained<Self, Next> {
        Chained { first: self, second: next }
    }
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sed_manager::DeviceSpec;
use sed_manager_gui_slint as ui;
use tracing::Span;

use crate::associative_model::AssociativeModel;
use crate::command_::{Command, CommandTx};
use crate::toast::ToastQueue;

//------------------------------------------------------------------------------
// Update classes
//------------------------------------------------------------------------------

/// An update to the UI that is not tied to the device list or a device.
pub type GeneralUpdate = Box<dyn FnOnce(GeneralUpdateContext<'_>) + Send>;

/// An update to the UI's list of devices (e.g. adding or removing rows).
pub type DeviceListUpdate = Box<dyn FnOnce(DeviceListUpdateContext<'_>) + Send>;

/// An update to the UI state of a single device.
pub type DeviceUpdate = Box<dyn FnOnce(DeviceUpdateContext<'_>) + Send>;

pub enum Update {
    General(GeneralUpdate),
    DeviceList(DeviceListUpdate),
    Device(PathBuf, DeviceUpdate),
}

/// The sending side of the update queue. Each update is sent together with the
/// span that it is traced under.
pub type UpdateTx = async_channel::Sender<(Span, Update)>;
pub type UpdateRx = async_channel::Receiver<(Span, Update)>;

impl Update {
    pub fn general(update: impl FnOnce(GeneralUpdateContext<'_>) + Send + 'static) -> Self {
        Self::General(Box::new(update))
    }

    pub fn device_list(update: impl FnOnce(DeviceListUpdateContext<'_>) + Send + 'static) -> Self {
        Self::DeviceList(Box::new(update))
    }

    pub fn device(path: impl Into<PathBuf>, update: impl FnOnce(DeviceUpdateContext<'_>) + Send + 'static) -> Self {
        Self::Device(path.into(), Box::new(update))
    }
}

//------------------------------------------------------------------------------
// General update context
//------------------------------------------------------------------------------

pub struct GeneralUpdateContext<'a> {
    window: &'a ui::MainWindow,
    toast_queue: &'a ToastQueue,
    command_tx: &'a CommandTx,
    span: &'a Span,
}

impl<'a> GeneralUpdateContext<'a> {
    pub fn new(
        window: &'a ui::MainWindow,
        toast_queue: &'a ToastQueue,
        command_tx: &'a CommandTx,
        span: &'a Span,
    ) -> Self {
        Self { window, toast_queue, command_tx, span }
    }

    /// Show a toast notification.
    pub fn toast(&self, toast: ui::Toast) {
        self.toast_queue.push(toast);
    }

    /// Submit a follow-up command to the command executor.
    pub fn enqueue(&self, command: Command) {
        let _: Result<_, _> = self.command_tx.try_send((self.span.clone(), command));
    }

    /// Return the main window.
    pub fn window(&self) -> &ui::MainWindow {
        self.window
    }
}

//------------------------------------------------------------------------------
// Device list update context
//------------------------------------------------------------------------------

pub struct DeviceListUpdateContext<'a> {
    device_list: &'a mut AssociativeModel<PathBuf, ui::Device>,
    device_specs: &'a mut HashMap<PathBuf, Option<DeviceSpec>>,
    toast_queue: &'a ToastQueue,
    command_tx: &'a CommandTx,
    span: &'a Span,
}

impl<'a> DeviceListUpdateContext<'a> {
    pub fn new(
        device_list: &'a mut AssociativeModel<PathBuf, ui::Device>,
        device_specs: &'a mut HashMap<PathBuf, Option<DeviceSpec>>,
        toast_queue: &'a ToastQueue,
        command_tx: &'a CommandTx,
        span: &'a Span,
    ) -> Self {
        Self { device_list, device_specs, toast_queue, command_tx, span }
    }

    /// The list of devices shown in the UI. Add or remove devices as necessary.
    pub fn device_list(&mut self) -> &mut AssociativeModel<PathBuf, ui::Device> {
        self.device_list
    }

    /// The specifications of the devices, needed for pretty UID translations.
    /// Keep it in sync with the device list.
    pub fn device_specs(&mut self) -> &mut HashMap<PathBuf, Option<DeviceSpec>> {
        self.device_specs
    }

    /// Show a toast notification.
    pub fn toast(&self, toast: ui::Toast) {
        self.toast_queue.push(toast);
    }

    /// Submit a follow-up command to the command executor.
    pub fn enqueue(&self, command: Command) {
        let _: Result<_, _> = self.command_tx.try_send((self.span.clone(), command));
    }
}

//------------------------------------------------------------------------------
// Device update context
//------------------------------------------------------------------------------

pub struct DeviceUpdateContext<'a> {
    path: &'a Path,
    device: &'a mut ui::Device,
    spec: Option<&'a DeviceSpec>,
    toast_queue: &'a ToastQueue,
    command_tx: &'a CommandTx,
    span: &'a Span,
}

impl<'a> DeviceUpdateContext<'a> {
    pub fn new(
        path: &'a Path,
        device: &'a mut ui::Device,
        spec: Option<&'a DeviceSpec>,
        toast_queue: &'a ToastQueue,
        command_tx: &'a CommandTx,
        span: &'a Span,
    ) -> Self {
        Self { path, device, spec, toast_queue, command_tx, span }
    }

    /// The path of the device this context is associated with.
    pub fn path(&self) -> &'a Path {
        self.path
    }

    /// The UI state of the device.
    pub fn device(&mut self) -> &mut ui::Device {
        self.device
    }

    /// The specification of the device's SSC, if known.
    pub fn spec(&self) -> Option<&'a DeviceSpec> {
        self.spec
    }

    /// Show a toast notification.
    pub fn toast(&self, toast: ui::Toast) {
        self.toast_queue.push(toast);
    }

    /// Submit a follow-up command to the command executor.
    pub fn enqueue(&self, command: Command) {
        let _: Result<_, _> = self.command_tx.try_send((self.span.clone(), command));
    }
}

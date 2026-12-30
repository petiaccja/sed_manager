//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::task::noop_waker_ref;
use sed_async::CancelSender;

/// Keep track of pending commands and make them cancellable.
pub struct CancellableSet {
    running_commands: Mutex<HashMap<PathBuf, Option<CancelSender>>>,
}

impl CancellableSet {
    pub fn new() -> Self {
        Self { running_commands: Default::default() }
    }

    /// Create a cancellation token that can be passed to a command. The command
    /// can check the token to see if it was cancelled.
    ///
    /// Only one command per device (identified by `path`) can be running at a
    /// time. If a command is already running, `None` is returned.
    ///
    /// To cancel the command to which you pass the returned token, call
    /// [`Self::cancel`] with the same `path`.
    pub fn get_token(self: Arc<Self>, path: PathBuf) -> Option<CancelToken> {
        let mut running_commands = self.running_commands.lock().unwrap();
        if running_commands.contains_key(&path) {
            None
        } else {
            let (token, sender) = sed_async::cancel_channel();
            running_commands.insert(path.clone(), Some(sender));
            drop(running_commands);
            Some(CancelToken { parent: self, inner: token, path, cancelled: false })
        }
    }

    /// Cancel the command currently running for the device given by `path`.
    /// Does nothing if there is no running command.
    pub fn cancel(&self, path: &Path) {
        if let Some(maybe_sender) = self.running_commands.lock().unwrap().get_mut(path)
            && let Some(sender) = maybe_sender.take()
        {
            sender.cancel();
        }
    }

    /// Removes a running command's entry, without cancelling it.
    fn clear(&self, path: &Path) {
        self.running_commands.lock().unwrap().remove(path);
    }
}

/// A token to check if a UI command has been cancelled.
pub struct CancelToken {
    parent: Arc<CancellableSet>,
    inner: sed_async::CancelToken,
    path: PathBuf,
    cancelled: bool,
}

impl CancelToken {
    /// Returns `true` if the token has been cancelled.
    pub fn cancelled(&mut self) -> bool {
        let mut cx = std::task::Context::from_waker(noop_waker_ref());
        self.cancelled = self.cancelled || self.inner.poll_unpin(&mut cx).is_ready();
        self.cancelled
    }
}

impl Drop for CancelToken {
    fn drop(&mut self) {
        self.parent.clear(&self.path);
    }
}

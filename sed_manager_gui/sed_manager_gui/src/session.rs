//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_manager::{Device, Error, LockingConfigSession, SetupSession};
use sed_packet::MaxBytes;
use sed_spec::objects::AuthorityRef;
use sed_tper::Error as TperError;

#[derive(Debug, Default)]
pub enum Session {
    #[default]
    None,
    Setup(SetupSession),
    LockingConfig(LockingConfigSession),
}

impl Session {
    /// Close the current session, returning to the [`None`] state.
    ///
    /// # Errors
    ///
    /// Closing a persistent session may fail due to the usual issues, like a
    /// spuriously rejected IOCTL or an invalid device state. In that case,
    /// you might want to perform a stack reset.
    ///
    /// When the session has already been closed (e.g. because of a stack reset),
    /// `close` succeeds and returns `Ok`.
    pub async fn close(&mut self) -> Result<(), Error> {
        match core::mem::replace(self, Session::None) {
            Self::None => Ok(()),
            Self::Setup(_setup_session) => Ok(()), // Not a persistent session, just drop.
            Self::LockingConfig(locking_session) => match locking_session.close().await {
                Err(Error::TperError(TperError::Closed)) => Ok(()), // Session is already closed.
                result => result,
            },
        }
    }

    /// Start a setup session on the primary SSC of the TPer.
    ///
    /// # Errors
    ///
    /// The session is first [`close`]d. This might fail, in which case an error
    /// is returned. Opening the setup session might also fail.
    ///
    /// [`close`]: Self.close
    pub async fn start_setup_session(&mut self, device: &Device) -> Result<&mut SetupSession, Error> {
        // We could better inform the caller that the closing of the previous
        // session failed, but they should anyway just do a stack reset.
        self.close().await?;

        let sid_session = device.start_setup_session().await?;
        *self = Self::Setup(sid_session);
        let Self::Setup(sid_session) = self else { unreachable!() };
        Ok(sid_session)
    }

    /// Start a locking config session on the primary SSC of the TPer.
    ///
    /// # Errors
    ///
    /// The session is first [`close`]d. This might fail, in which case an error
    /// is returned. Opening the locking config session might also fail.
    ///
    /// [`close`]: Self.close
    pub async fn start_locking_config_session(
        &mut self,
        device: &Device,
        authority: AuthorityRef,
        password: Option<MaxBytes<32>>,
    ) -> Result<&LockingConfigSession, Error> {
        self.close().await?;

        let locking_session = device.start_locking_config_session(authority, password).await?;
        *self = Self::LockingConfig(locking_session);
        let Self::LockingConfig(locking_session) = self else { unreachable!() };
        Ok(locking_session)
    }

    /// Check if the session is open, or if it has been closed/aborted (usually
    /// due to a stack reset).
    ///
    /// - No session: `false` is always returned.
    /// - Setup session: `true` is always returned.
    /// - Locking config session: the underlying session is checked.
    pub async fn is_open(&self) -> bool {
        match self {
            Session::None => false,
            Session::Setup(_) => true,
            Session::LockingConfig(inner) => inner.is_open().await,
        }
    }

    /// Check if the current session is a secondary SP session (i.e. Locking or
    /// KPIO) and if that session is currently open.
    pub async fn is_secondary_session_active(&self) -> bool {
        self.is_open().await && matches!(self, Session::LockingConfig(_))
    }
}

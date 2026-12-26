//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io;
use std::sync::Arc;

use sed_manager::Error as SedError;

use crate::ui_conv::ConversionError;

#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error("Expected a {expected} to be the currently open session")]
    MismatchedSession { expected: &'static str },
    #[error(transparent)]
    Sed(#[from] SedError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    InvalidInput(#[from] InputError),
    #[error(transparent)]
    Conversion(#[from] ConversionError),
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum FileError {
    // The errors get into the logs, but the path must not, as it may contain
    // the name of the user.
    #[error("Could not access the file: {cause}")]
    Io {
        #[source]
        cause: Arc<io::Error>,
    },
    #[error("The file can be at maximum {maximum_size} bytes, but it is {actual_size} bytes")]
    FileTooBig { maximum_size: u64, actual_size: u64 },
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum InputError {
    #[error("The provided password is {provided} bytes long, but the maximum is {limit} bytes")]
    PasswordTooLong { limit: usize, provided: usize },
}

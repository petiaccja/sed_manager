//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use sed_manager::Error as SedError;

use crate::ui_conv::ConversionError;

#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error("The command was skipped.")]
    CommandSkipped,
    #[error("Expected a {expected} to be the currently open session")]
    MismatchedSession { expected: &'static str },
    #[error(transparent)]
    Sed(#[from] SedError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error("The command was cancelled. Results may be partially applied.")]
    CommandCancelled,
    #[error(transparent)]
    InvalidInput(#[from] InputError),
    #[error(transparent)]
    Conversion(#[from] ConversionError),
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum FileError {
    #[error("{file}: {cause}")]
    Io {
        file: PathBuf,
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

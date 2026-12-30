//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

/// Partially redact a serial number for logging.
//
// The serial number uniquely identifies the drive, thus it might be used to
// identify its owner. Only the first two characters are kept.
pub fn redact_serial_number(serial_number: &str) -> String {
    format!("{}...", String::from_iter(serial_number.chars().take(2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_serial_number_() {
        assert_eq!(redact_serial_number("QWXHP3G5ZUP6"), "QW...");
        assert_eq!(redact_serial_number(""), "...");
    }
}

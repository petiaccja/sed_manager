//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_packet::MaxBytes;

/// The MSID's PIN for the virtual devices. Same as the SID's PIN for factory state devices.
pub const MSID_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"password");

/// The PSID's PIN for the virtual devices.
pub const PSID_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"recovery");

/// A password that can be used to change the default (e.g. MSID) password.
pub const NEW_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"cornstalk-delivery-reawake");

/// A password that can be used to change [`NEW_PASSWORD`] or the password of
/// another authority.
pub const SECOND_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"wool-agreeing-sushi");

/// A password that is never set on any device, so authenticating with it fails.
pub const WRONG_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"unwired-mustard-glacier");

/// A password that does not fit into the device's limit of 32 bytes.
pub const TOO_LONG_PASSWORD: &str = "lisp-corny-aliens-gradient-scrimmage-angled";

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_packet::MaxBytes;

/// The MSID's PIN for the virtual devices. Same as the SID's PIN for factory state devices.
/// For Enterprise, it's also the initial PIN of the `EraseMaster` and `BandMasterN` authorities.
pub const MSID_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"sneeze-earplugs-buffalo");

/// The PSID's PIN for the virtual devices.
pub const PSID_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"monsoon-crank-tightness");

/// A password that can be used to change the default (e.g. MSID) password.
pub const NEW_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"cornstalk-delivery-reawake");

/// A password that can be used to change [`NEW_PASSWORD`] or the password of
/// another authority.
pub const SECOND_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"wool-agreeing-sushi");

/// A password that is never set on any device, so authenticating with it fails.
pub const WRONG_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"unwired-mustard-glacier");

/// A password that does not fit into the device's limit of 32 bytes.
pub const TOO_LONG_PASSWORD: &str = "lisp-corny-aliens-gradient-scrimmage-angled";

/// The preconfigurations' password for `AdminN` authorities.
pub const INITIAL_ADMIN_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"cushy-subdued-asleep");

/// The preconfigurations' password for `UserN` authorities.
pub const INITIAL_USER_PASSWORD: MaxBytes<32> = MaxBytes::from_array(*b"divisible-pagan-twisty");

/// The serial number of the virtual devices. It's not a credential, but it can identify
/// the owner of the device, so it must not appear in the logs either.
pub const SERIAL_NUMBER: &str = "QWXHP3G5ZUP6";

/// A unique user name that can be used for the `CommonName` fields and identified by
/// the secret leak detector.
pub const COMMON_NAME_ALICE: &str = "Alice Althea Adams Adison";

/// A unique name for a locking range that can be used for the `CommonName` field of
/// the `Locking` table and identified by the secret leak detector.
pub const COMMON_NAME_ALICE_RANGE: &str = "Alice's locking range q7v3";

/// The vendor-unique bytes of the Level 0 discovery header of the virtual devices. Vendors
/// may put identifying data (e.g. a serial number) there, so it must not appear in the logs.
pub const DISCOVERY_VENDOR_UNIQUE: [u8; 32] = *b"kestrel-plinth-azure-moxie-4417!";

/// A unique string that can be used in temporary files where the file path is
/// sensitive information. This way secret leaks can be detected.
pub const FILE_PATH_MARKER: &str = "c5m1tcwyx04v";

/// A unique string that can be used in temporary files where the file path is
/// sensitive information. This way secret leaks can be detected.
pub const BYTE_TABLE_SECRET: &[u8] = b"ckB*muZBPH6%+g+Rd8Zv%]A6";

/// All secrets defined in this module as bytes. Can be used for secret leak detection.
pub fn all_secrets() -> [Vec<u8>; 14] {
    [
        MSID_PASSWORD.to_vec(),
        PSID_PASSWORD.to_vec(),
        NEW_PASSWORD.to_vec(),
        SECOND_PASSWORD.to_vec(),
        WRONG_PASSWORD.to_vec(),
        TOO_LONG_PASSWORD.as_bytes().to_vec(),
        INITIAL_ADMIN_PASSWORD.to_vec(),
        INITIAL_USER_PASSWORD.to_vec(),
        SERIAL_NUMBER.as_bytes().to_vec(),
        COMMON_NAME_ALICE.as_bytes().to_vec(),
        COMMON_NAME_ALICE_RANGE.as_bytes().to_vec(),
        DISCOVERY_VENDOR_UNIQUE.to_vec(),
        FILE_PATH_MARKER.as_bytes().to_vec(),
        BYTE_TABLE_SECRET.to_vec(),
    ]
}

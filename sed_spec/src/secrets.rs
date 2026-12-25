//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_packet::TableRef;

use crate::uid_registry::core::shared::table_id;
use crate::uid_registry::kpio::key_per_io::table_id as kpio_kpio_table_id;
use crate::uid_registry::opal_2::admin::table_id as opal_admin_table_id;

/// The list of table columns that are known NOT to contain secrets or personally
/// identifiable information.
///
/// The following information is considered sentive (the list may not be exhaustive):
/// - Passwords (e.g. `C_PIN` table)
/// - Private keys (e.g. `C_RSA_*` tables)
/// - Key and cipher state (e.g. `C_AES_*` tables)
/// - Keys (e.g. `K_AES_*`, `KeyEncryptionKey` tables)
/// - Derived and hashed data (e.g. `H_SHA_*` tables)
/// - Arbitrary data (e.g. `Log` table)
/// - Personally identifiable information (e.g. `CommonName` column, device GUDID)
///
/// The `CommonName` is blacklisted on purpose in all tables.
const WHITELIST: &[(TableRef, &[u16])] = &[
    (table_id::TABLE, &[0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]),
    (table_id::SP_INFO, &[0, 1, 2, 3, 4, 5, 6]),
    (table_id::SP_TEMPLATES, &[0, 1, 2, 3]),
    (table_id::COLUMN, &[0, 1, 3, 4, 5, 6, 7, 8]),
    (table_id::TYPE, &[0, 1, 3, 4]),
    (table_id::METHOD_ID, &[0, 1, 3]),
    (table_id::ACCESS_CONTROL, &[0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]),
    (table_id::ACE, &[0, 1, 3, 4]),
    (
        table_id::AUTHORITY,
        &[
            0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
        ],
    ),
    (table_id::CERTIFICATES, &[0, 1, 3, 4]),
    // Not safe: PIN.
    (table_id::C_PIN, &[0, 1, 4, 5, 6, 7]),
    // Not safe: Pr_Exp, P, Q, Dmp1, Dmq1, Iqmp (private key).
    (table_id::C_RSA_1024, &[0, 1, 3, 4, 5, 12, 13, 14]),
    // Not safe: Pr_Exp, P, Q, Dmp1, Dmq1, Iqmp (private key).
    (table_id::C_RSA_2048, &[0, 1, 3, 4, 5, 12, 13, 14]),
    // Not safe: Key, ResidualData (cipher state).
    (table_id::C_AES_128, &[0, 1, 4, 5, 7]),
    // Not safe: Key, ResidualData (cipher state).
    (table_id::C_AES_256, &[0, 1, 4, 5, 7]),
    // Not safe: alpha (private key).
    (table_id::C_EC_160, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_192, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_224, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_256, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_384, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_521, &[0, 1, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13]),
    // Not safe: alpha (private key).
    (table_id::C_EC_163, &[0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16]),
    // Not safe: alpha (private key).
    (table_id::C_EC_233, &[0, 1, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14]),
    // Not safe: alpha (private key).
    (table_id::C_EC_283, &[0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16]),
    // Not safe: Key.
    (table_id::C_HMAC_160, &[0, 1, 4]),
    // Not safe: Key.
    (table_id::C_HMAC_256, &[0, 1, 4]),
    // Not safe: Key.
    (table_id::C_HMAC_384, &[0, 1, 4]),
    // Not safe: Key.
    (table_id::C_HMAC_512, &[0, 1, 4]),
    (table_id::SECRET_PROTECT, &[0, 1, 2, 3]),
    // Not safe: GUDID (serial number).
    (table_id::T_PER_INFO, &[0, 1, 3, 4, 5, 6, 7, 8]),
    (table_id::CRYPTO_SUITE, &[0, 1, 2, 3, 4, 5, 6]),
    (table_id::TEMPLATE, &[0, 1, 2, 3, 4]),
    (table_id::SP, &[0, 1, 2, 3, 4, 5, 6, 7]),
    (table_id::CLOCK_TIME, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]),
    // Not safe: Proof, Accumulator (derived from the hashed data).
    (table_id::H_SHA_1, &[0, 1, 5]),
    // Not safe: Proof, Accumulator (derived from the hashed data).
    (table_id::H_SHA_256, &[0, 1, 5]),
    // Not safe: Proof, Accumulator (derived from the hashed data).
    (table_id::H_SHA_384, &[0, 1, 5]),
    // Not safe: Proof, Accumulator (derived from the hashed data).
    (table_id::H_SHA_512, &[0, 1, 5]),
    (table_id::LOCKING_INFO, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
    (
        table_id::LOCKING,
        &[
            0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
        ],
    ),
    (table_id::MBR_CONTROL, &[0, 1, 2, 3]),
    (table_id::MBR, &[0]),
    // Not safe: Key.
    (table_id::K_AES_128, &[0, 1, 4]),
    // Not safe: Key.
    (table_id::K_AES_256, &[0, 1, 4]),
    // Not safe: Data (arbitrary contents).
    (table_id::LOG, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    (table_id::LOG_LIST, &[0, 1, 3, 4, 5]),
    (opal_admin_table_id::DATA_REMOVAL_MECHANISM, &[0, 1]),
    (kpio_kpio_table_id::KEY_TAG_ALLOCATION, &[0, 1, 3, 4, 5, 6]),
    // Not safe: Key.
    (kpio_kpio_table_id::KEY_ENCRYPTION_KEY, &[0, 1, 3, 4, 5, 6, 7]),
    (kpio_kpio_table_id::KPIO_POLICIES, &[0, 1, 2, 3, 4, 5, 6, 7, 8]),
    (kpio_kpio_table_id::KEY_PER_IO_PUBLIC_KEY_CERTIFICATE_DATA, &[0]),
];

pub fn is_sensitive_data(table: TableRef, column: u16) -> bool {
    let Ok(table_idx) = WHITELIST.binary_search_by_key(&table, |(table, _)| *table) else {
        return true;
    };
    let safe_columns = &WHITELIST[table_idx].1;
    !safe_columns.binary_search(&column).is_ok()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use sed_packet::TableRef;

    use crate::uid_registry::opal_2::locking::table_id as opal_locking_table_id;

    use super::*;

    #[test]
    fn tables_are_sorted_and_unique() {
        assert!(WHITELIST.is_sorted_by_key(|(table_uid, _)| table_uid));
        assert!(WHITELIST.array_windows::<2>().all(|[first, second]| first.0 != second.0));
    }

    #[test]
    fn columns_are_sorted_and_unique() {
        for (table_uid, safe_columns) in WHITELIST {
            assert!(safe_columns.is_sorted(), "unsorted columns for {table_uid}");
            assert!(
                safe_columns.array_windows::<2>().all(|[first, second]| first != second),
                "duplicate columns for {table_uid}"
            );
        }
    }

    #[rstest]
    #[case::sensitive_field(table_id::C_PIN, 3, true)]
    #[case::non_sensitive_field(table_id::C_PIN, 4, false)]
    #[case::sensitive_byte_table(opal_locking_table_id::DATA_STORE, 0, true)]
    #[case::non_sensitive_byte_table(table_id::MBR, 0, false)]
    #[case::unknown_table(TableRef::new(0x0100_0000_0000_0000), 0, true)]
    #[case::unknown_column(table_id::TABLE, 100, true)]
    fn is_sensitive_data_(#[case] table: TableRef, #[case] column: u16, #[case] expected: bool) {
        assert_eq!(is_sensitive_data(table, column), expected);
    }
}

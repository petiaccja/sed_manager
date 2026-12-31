//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_spec::methods::MethodStatus;
use sed_spec::objects::{KAes128Ref, KAes128RefExt as _, KAes256Ref, KAes256RefExt as _, LockingRangeRef, MediaKeyRef};
use sed_spec::uid_registry::{common, enterprise};
use sed_tper::{Error as TperError, Session};
use tracing::instrument;

/// Which media encryption key tables the device has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyTableSupport {
    pub aes_128: bool,
    pub aes_256: bool,
}

impl KeyTableSupport {
    /// Determine which of the `K_AES_128` and `K_AES_256` tables the device
    /// supports.
    ///
    /// The key of the `GlobalRange` is mandatory in both tables, so the table
    /// exists exactly when the key exists.
    #[instrument(skip(session), ret, err)]
    pub async fn query(session: &Session) -> Result<Self, TperError> {
        use common::locking::{k_aes_128, k_aes_256};

        Ok(Self {
            aes_128: media_key_exists(session, k_aes_128::GLOBAL_RANGE_KEY.into()).await?,
            aes_256: media_key_exists(session, k_aes_256::GLOBAL_RANGE_KEY.into()).await?,
        })
    }
}

/// Return the 128- and 256-bit media keys that belong to the locking range.
///
/// The keys are derived from the UID of the locking range alone. The device
/// may support only one of the key tables, so the keys may not exist. Returns
/// [`None`] if the locking range is not known.
pub(super) fn get_locking_range_candidate_keys(locking_range: LockingRangeRef) -> Option<(KAes128Ref, KAes256Ref)> {
    use common::locking::k_aes_128::{GLOBAL_RANGE_KEY as GLOBAL_RANGE_KEY_128, RANGE_KEY as RANGE_KEY_128};
    use common::locking::k_aes_256::{GLOBAL_RANGE_KEY as GLOBAL_RANGE_KEY_256, RANGE_KEY as RANGE_KEY_256};
    use common::locking::locking::{GLOBAL_RANGE, RANGE};
    use enterprise::locking::k_aes_128::BAND_KEY as BAND_KEY_128;
    use enterprise::locking::k_aes_256::BAND_KEY as BAND_KEY_256;
    use enterprise::locking::locking::BAND;

    match locking_range {
        GLOBAL_RANGE => Some((GLOBAL_RANGE_KEY_128, GLOBAL_RANGE_KEY_256)),
        _ if let Some(index) = RANGE.index_of(locking_range) => {
            Some((RANGE_KEY_128.get(index)?, RANGE_KEY_256.get(index)?))
        }
        _ if let Some(index) = BAND.index_of(locking_range) => {
            Some((BAND_KEY_128.get(index)?, BAND_KEY_256.get(index)?))
        }
        _ => None,
    }
}

/// Check if the media key exists on the device by reading its `Mode`.
///
/// The SSCs make the `Mode` column readable by `Anybody`, so reading it always
/// succeeds if the key exists, regardless of the authenticated authority.
#[instrument(skip(session), ret, err)]
pub(super) async fn media_key_exists(session: &Session, media_key: MediaKeyRef) -> Result<bool, TperError> {
    use MethodStatus::{InvalidParameter, NotAuthorized};

    let mode = match media_key {
        MediaKeyRef::Aes128(media_key) => session.get_field(media_key.mode()).await,
        MediaKeyRef::Aes256(media_key) => session.get_field(media_key.mode()).await,
    };
    match mode {
        Ok(_) => Ok(true),
        // A missing key has no row in the AccessControl table, which should be
        // reported as `NotAuthorized`. The specification is not explicit about
        // missing objects, so `InvalidParameter` is accepted as well.
        Err(TperError::MethodCallFailed(NotAuthorized | InvalidParameter)) => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use googletest::assert_that;
    use googletest::matchers::*;
    use rstest::rstest;
    use sed_async::TokioRuntime;
    use sed_packet::com_id::ComIdExt;
    use sed_spec::ssc::Ssc;
    use sed_telemetry::with_tracing;
    use sed_tper::Tper;
    use sed_virtual_device::credentials::NEW_PASSWORD;
    use sed_virtual_device::{BASE_COM_ID, VirtualDevice};

    use super::*;
    use crate::{DeviceSpec, SetupSession};

    use common::locking::locking::{GLOBAL_RANGE, RANGE};
    use common::locking::{k_aes_128, k_aes_256};
    use enterprise::locking::locking::BAND;
    use enterprise::locking::{k_aes_128 as ent_k_aes_128, k_aes_256 as ent_k_aes_256};

    /// Activates the locking SP and starts an unauthenticated session on it.
    async fn setup(ssc: Ssc) -> (Tper, Arc<VirtualDevice>, Session) {
        let runtime = TokioRuntime::current().unwrap();
        let device = Arc::new(VirtualDevice::with_ssc(ssc));
        let tper = Tper::connect(BASE_COM_ID, ComIdExt(0), None, device.clone(), &runtime);
        let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();

        let setup_session = SetupSession::new(&tper, spec);
        setup_session.take_ownership(NEW_PASSWORD).await.unwrap();
        if ssc.activate_supported() {
            setup_session.activate_secondary_sp(NEW_PASSWORD).await.unwrap();
        }

        let session = tper.start_session(ssc.secondary_sp(), None, None).await.unwrap();
        (tper, device, session)
    }

    #[rstest]
    #[case::global_range(GLOBAL_RANGE, Some((k_aes_128::GLOBAL_RANGE_KEY, k_aes_256::GLOBAL_RANGE_KEY)))]
    #[case::first_range(RANGE.start, Some((k_aes_128::RANGE_KEY.start, k_aes_256::RANGE_KEY.start)))]
    #[case::last_range(RANGE.last().unwrap(), Some((k_aes_128::RANGE_KEY.last().unwrap(), k_aes_256::RANGE_KEY.last().unwrap())))]
    #[case::first_band(BAND.start, Some((ent_k_aes_128::BAND_KEY.start, ent_k_aes_256::BAND_KEY.start)))]
    #[case::last_band(BAND.last().unwrap(), Some((ent_k_aes_128::BAND_KEY.last().unwrap(), ent_k_aes_256::BAND_KEY.last().unwrap())))]
    #[case::past_last_range(RANGE.end, None)]
    #[case::past_last_band(BAND.end, None)]
    #[case::null(LockingRangeRef::null(), None)]
    fn get_locking_range_candidate_keys_(
        #[case] locking_range: LockingRangeRef,
        #[case] expected: Option<(KAes128Ref, KAes256Ref)>,
    ) {
        assert_eq!(get_locking_range_candidate_keys(locking_range), expected);
    }

    #[tokio::test]
    #[with_tracing]
    async fn media_key_exists_present() {
        let (_tper, _device, session) = setup(Ssc::OpalV2).await;
        assert_that!(media_key_exists(&session, k_aes_256::GLOBAL_RANGE_KEY.into()).await, ok(eq(&true)));
    }

    #[tokio::test]
    #[with_tracing]
    async fn media_key_exists_missing_table() {
        let (_tper, _device, session) = setup(Ssc::OpalV2).await;
        let key = k_aes_128::GLOBAL_RANGE_KEY;

        // Make sure that we're testing the right error.
        let not_authorized = TperError::MethodCallFailed(MethodStatus::NotAuthorized);
        assert_that!(session.get_field(key.mode()).await, err(eq(&not_authorized)));

        assert_that!(media_key_exists(&session, key.into()).await, ok(eq(&false)));
    }

    #[tokio::test]
    #[with_tracing]
    async fn media_key_exists_missing_object() {
        let (_tper, device, session) = setup(Ssc::OpalV2).await;
        let key = k_aes_256::GLOBAL_RANGE_KEY;
        // The object's `AccessControl` entry is kept.
        device.modify(|tper| {
            tper.locking.as_mut().unwrap().k_aes_256.as_mut().unwrap().remove(&key).unwrap();
        });

        // Make sure that we're testing the right error.
        let invalid_parameter = TperError::MethodCallFailed(MethodStatus::InvalidParameter);
        assert_that!(session.get_field(key.mode()).await, err(eq(&invalid_parameter)));

        assert_that!(media_key_exists(&session, key.into()).await, ok(eq(&false)));
    }

    #[tokio::test]
    #[with_tracing]
    async fn media_key_exists_session_closed() {
        let (tper, _device, session) = setup(Ssc::OpalV2).await;
        tper.stack_reset(BASE_COM_ID, ComIdExt(0)).await.unwrap();
        assert_that!(media_key_exists(&session, k_aes_256::GLOBAL_RANGE_KEY.into()).await, err(anything()));
    }

    #[tokio::test]
    #[with_tracing]
    #[rstest]
    #[case::enterprise(Ssc::Enterprise, KeyTableSupport { aes_128: false, aes_256: true })]
    #[case::opal_2(Ssc::OpalV2, KeyTableSupport { aes_128: false, aes_256: true })]
    #[case::pyrite_2(Ssc::PyriteV2, KeyTableSupport { aes_128: false, aes_256: false })]
    async fn key_table_support_query(#[case] ssc: Ssc, #[case] expected: KeyTableSupport) {
        let (_tper, _device, session) = setup(ssc).await;
        assert_that!(KeyTableSupport::query(&session).await, ok(eq(&expected)));
    }
}

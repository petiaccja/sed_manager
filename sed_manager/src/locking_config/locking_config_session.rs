//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::cmp::min;

use sed_packet::token_stream::token::{Atom, LongAtom};
use sed_packet::{MaxBytes, Uid};
use sed_spec::methods::{MethodStatus, SetBytes};
use sed_spec::objects::{
    AceRefExt, Authority, AuthorityRef, AuthorityRefExt, CPinRef, CPinRefExt, LockingInfoExt, LockingRange,
    LockingRangeRef, LockingRangeRefExt, MbrControl, MediaKeyRef, TableDescRefExt,
};
use sed_spec::ssc::EraseMethod;
use sed_spec::uid_registry::common;
use sed_spec::uid_registry::core::shared::{locking_info, mbr_control, table, table_id};
use sed_tper::{Error as TperError, Session, Tper};
use tracing::{debug, instrument};

use crate::locking_config::access_control::plan_aces;
use crate::locking_config::authority_plan::{AuthorityPlanError, AuthorityPlanner};
use crate::locking_config::locking_range_plan::{LockingRangePlanner, LockingRangeStep};
use crate::locking_config::media_key::{get_locking_range_candidate_keys, media_key_exists};
use crate::locking_config::plan::check_matching_current_all;
use crate::{AccessControlPlanError, Aces, Alignment, DeviceSpec, Error, LockingRangePlanError};

/// Configures the locking SP of the TPer, like locking ranges and authorities.
///
/// This is a persistent session and holds a [`Session`] object for the
/// lifetime of the object. Requests to configure the locking SP are performed
/// within that session.
#[derive(Debug)]
pub struct LockingConfigSession {
    spec: DeviceSpec,
    session: Session,
}

impl LockingConfigSession {
    /// Start the configuration session on the locking SP as `authority`. The
    /// permissions of the authority determine which actions can be performed.
    ///
    /// For devices that support multiple SSCs, the chosen SSC is identified
    /// by the `spec`.
    #[instrument(level = "info", skip(tper, password), ret, err)]
    pub async fn login(
        tper: &Tper,
        spec: DeviceSpec,
        authority: AuthorityRef,
        password: Option<MaxBytes<32>>,
    ) -> Result<Self, Error> {
        if spec.locking_desc.is_none() {
            return Err(Error::IncompatibleSsc);
        }
        let session = tper.start_session(spec.ssc().secondary_sp(), Some(authority), password).await?;
        Ok(Self { spec, session })
    }

    /// Return the [`DeviceSpec`] this session is using.
    pub fn spec(&self) -> &DeviceSpec {
        &self.spec
    }

    /// Check if the session is open, or if it has been closed/aborted (usually
    /// due to a stack reset).
    pub async fn is_open(&self) -> bool {
        self.session.is_open().await
    }

    /// Close the internal session to the SP. See [`Session::close`] for how
    /// [`Drop`] is handled.
    pub async fn close(self) -> Result<(), Error> {
        self.session.close().await.map_err(|err| err.into())
    }

    /// Get the list of authorities and their columns.
    ///
    /// This function will attempt to retrieve all columns of the authorities.
    /// The columns returned may vary based on which authority is authenticated
    /// in this session.
    #[instrument(level = "info", skip(self), ret, err)]
    pub async fn get_authorities(&self) -> Result<Vec<Authority>, Error> {
        let authority_refs = self.session.next::<{ table_id::AUTHORITY.to_u64() }>(None, None).await?;
        let mut authorities = Vec::new();
        for authority_ref in authority_refs {
            let authority = self.session.get_object(authority_ref, ..).await?;
            authorities.push(crate::setup_session::append_authority_uid_and_op(authority_ref, authority));
        }
        Ok(authorities)
    }

    /// Get the list of locking ranges and their columns.
    ///
    /// This function will attempt to retrieve all columns of the locking ranges.
    /// The columns returned may vary based on which authority is authenticated
    /// in this session.
    #[instrument(level = "info", skip(self), ret, err)]
    pub async fn get_locking_ranges(&self) -> Result<Vec<LockingRange>, Error> {
        let range_refs = self.session.next(None, None).await?;
        let mut ranges = Vec::new();
        for range_ref in range_refs {
            let range: LockingRange = self.session.get_object(range_ref, ..).await?;
            ranges.push(LockingRange { uid: range.uid.or(Some(range_ref)), ..range });
        }
        Ok(ranges)
    }

    /// Get MBR table size.
    ///
    /// # Errors
    ///
    /// Besides the usual, an invalid parameter error is returned if the MBR is
    /// not supported. (In this case, the Table table has no entry for the MBR
    /// table.)
    #[instrument(level = "info", skip(self), ret, err)]
    pub async fn get_mbr_size(&self) -> Result<u32, Error> {
        self.session.get_field(table::MBR.rows()).await.map_err(Error::check_missing)
    }

    /// Get the MBR control parameters.
    ///
    /// Some columns of the MBR object may not be returned if the authenticated
    /// authority has no rights to read them.
    ///
    /// # Errors
    ///
    /// Besides the usual, an invalid parameter error is returned if the MBR is
    /// not supported. (In this case, the MBRControl table is missing.)
    #[instrument(level = "info", skip(self), ret, err)]
    pub async fn get_mbr_control(&self) -> Result<MbrControl, Error> {
        self.session.get_object(mbr_control::MBR_CONTROL, ..).await.map_err(Error::check_missing)
    }

    /// Get the locking range alignment requirements.
    ///
    /// If the device does not specify the alignment requirements (e.g.
    /// Enterprise, Opal 1.x), or the device only partially specifies the
    /// requiements (not actually allowed by spec), the missing fields are
    /// defaulted (See [`Alignment`]).
    #[instrument(level = "info", skip(self), ret, err)]
    pub async fn get_alignment(&self) -> Result<Alignment, Error> {
        let maybe_locking_info: Result<LockingInfoExt, _> =
            self.session.get_object(locking_info::LOCKING_INFO, 7..11).await;
        match maybe_locking_info {
            Ok(LockingInfoExt { alignment_required, alignment_granularity, lowest_aligned_lba, .. }) => Ok(Alignment {
                alignment_required: alignment_required.unwrap_or(Alignment::default().alignment_required),
                alignment_granularity: alignment_granularity
                    .unwrap_or(Alignment::default().alignment_granularity)
                    .max(1),
                lowest_aligned_lba: lowest_aligned_lba.unwrap_or(Alignment::default().lowest_aligned_lba),
            }),
            Err(sed_tper::Error::MethodCallFailed(MethodStatus::InvalidParameter)) => Ok(Alignment::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// Set the locking ranges to their `desired` value.
    ///
    /// When `expected` is provided, this function performs a compare-and-swap.
    /// If the current state of the locking ranges, as retrieved from the device,
    /// matches that given by `expected`, the ranges are updated to `desired`.
    /// If there is a mismatch, the ranges aren't updated and an error is returned.
    ///
    /// Only the fields of the [`LockingRange`] object of `desired` that are set
    /// to [`Some`] value are changed. Except for the UID, ranges should not
    /// attempt to set read-only or unauthorized fields, or else the device will
    /// reject the request and an error will be returned.
    ///
    /// Before writing anything to the device, the `desired` ranges are checked
    /// and rejected early if the device would reject them anyway. This avoids
    /// partial writes to the device, but the update procedure may still fail
    /// in the middle, leaving some ranges updated and other not. In either cases,
    /// an error is returned.
    #[instrument(skip(self), err)]
    pub async fn set_locking_ranges(
        &self,
        expected: Option<&[LockingRange]>,
        desired: &[LockingRange],
        capacity: u64,
    ) -> Result<(), Error> {
        let current = self.get_locking_ranges().await?;
        if let Some(expected) = expected {
            check_matching_current_all(expected, &current).map_err(LockingRangePlanError::from)?;
        }

        let alignment = self.get_alignment().await?;
        let planner = LockingRangePlanner::new(current, desired.iter().cloned())?;
        planner.check_alignment(&alignment)?;
        planner.check_within_capacity(capacity)?;

        let plan = planner.plan();
        debug!(plan = ?plan);
        for step in plan {
            match step {
                LockingRangeStep::Collapse(uid) => self.collapse_locking_range(uid).await,
                LockingRangeStep::Set { uid, changes } => self.set_locking_range(uid, changes).await,
            }
            .map_err(Error::LockingRangeUpdateFailed)?;
        }

        Ok(())
    }

    /// Erase the locking range.
    ///
    /// Uses the `GenKey` or `Erase` (Enterprise SSC) functions to discard the
    /// key associated with the locking range. On Enterprise, `Erase` resets the
    /// associated `BandMaster` authority as well.
    ///
    /// # Errors
    ///
    /// Besides the usual, [`Error::NotSupported`] is returned if the device
    /// does not use media encryption (e.g. Pyrite), as there is no key to
    /// discard.
    #[instrument(skip(self), err)]
    pub async fn erase_locking_range(&self, locking_range: LockingRangeRef) -> Result<(), Error> {
        let media_encryption = self.spec.locking_desc.as_ref().is_some_and(|desc| desc.media_encryption);
        let erase_method = self.spec.ssc().erase_method();

        match (media_encryption, erase_method) {
            (true, EraseMethod::Erase) => self.session.erase(locking_range).await.map_err(Into::into),
            (true, EraseMethod::GenKey) => {
                let keys = self.get_active_key(locking_range).await?;
                for key in &keys {
                    self.session.gen_key(*key, None, None).await?;
                }
                if keys.is_empty() { Err(Error::NotSupported) } else { Ok(()) }
            }
            _ => Err(Error::NotSupported),
        }
    }

    /// Set the authorities to their `desired` value.
    ///
    /// Like [`set_locking_ranges`], it performs a compare-and-swap, and only
    /// changes the authorities on the devise if `expected` matches the current
    /// state of the authorities.
    ///
    /// [`set_locking_ranges`]: Self::set_locking_ranges
    #[instrument(skip(self), err)]
    pub async fn set_authorities(&self, expected: Option<&[Authority]>, desired: &[Authority]) -> Result<(), Error> {
        let current = self.get_authorities().await?;
        if let Some(expected) = expected {
            check_matching_current_all(expected, &current).map_err(AuthorityPlanError::from)?;
        }

        let planner = AuthorityPlanner::new(current, desired.iter().cloned())?;

        let plan = planner.plan();
        debug!(plan = ?plan);
        for step in plan {
            let changes = Authority { uid: None, ..step.changes };
            self.session.set_object(step.uid, changes).await.map_err(Error::AuthorityUpdateFailed)?;
        }

        Ok(())
    }

    /// Set the access control elements to their `desired` value.
    ///
    /// Only the [`Loaded`] expressions of `desired` are written, and only those
    /// that differ from what's on the device. To change an ACE, its expression
    /// must therefore be `Loaded`.
    ///
    /// When `expected` is provided, this function performs a compare-and-swap,
    /// like [`set_locking_ranges`]. The comparison always fails for [`Assumed`]
    /// expressions, so authorities that can't read the ACEs have to pass
    /// [`None`], which writes without comparing.
    ///
    /// The update procedure may fail in the middle, leaving some ACEs updated
    /// and others not.
    ///
    /// [`Loaded`]: crate::AceExpr::Loaded
    /// [`Assumed`]: crate::AceExpr::Assumed
    /// [`set_locking_ranges`]: Self::set_locking_ranges
    #[instrument(skip(self), err)]
    pub async fn set_access_control(&self, expected: Option<&Aces>, desired: &Aces) -> Result<(), Error> {
        let current = self.get_access_control().await?;
        if let Some(expected) = expected
            && !expected.matches(&current)
        {
            return Err(AccessControlPlanError::CurrentNotMatchingExpected.into());
        }

        let plan = plan_aces(self.spec.ssc(), &current, desired)?;
        debug!(plan = ?plan);

        for (ace, boolean_expr) in plan {
            self.session
                .set_field(ace.boolean_expr(), boolean_expr)
                .await
                .map_err(Error::AccessControlUpdateFailed)?;
        }

        Ok(())
    }

    /// Change the password of the given `authority` to `password`.
    ///
    /// You need to be authenticated as an authority who has the permission to
    /// change the given `authority's` password, or else this call will fail.
    #[instrument(skip(self, password), err)]
    pub async fn change_password(&self, authority: AuthorityRef, password: MaxBytes<32>) -> Result<(), Error> {
        use MethodStatus::{InvalidParameter, NotAuthorized};
        use common::locking::authority::USER;
        use common::locking::c_pin::USER as C_PIN_USER;

        let c_pin_ref = match self.session.get_field(authority.credential()).await {
            Ok(credential) => CPinRef::try_from(credential).map_err(|_| Error::NotAPasswordAuthority)?,
            Err(TperError::MethodCallFailed(NotAuthorized)) if let Some(index) = USER.index_of(authority) => {
                C_PIN_USER.get(index).ok_or(TperError::MethodCallFailed(InvalidParameter))?
            }
            Err(err) => return Err(err.into()),
        };
        self.session.set_field(c_pin_ref.pin(), password).await.map_err(Into::into)
    }

    /// Get the most important access control elements from the device.
    ///
    /// If you're authenticated as an authority that doesn't have permission to
    /// read the ACE objects, the returned ACEs are the initial configuration of
    /// the device.
    ///
    /// # Errors
    ///
    /// Besides the usual, a not authorized error is returned on Enterprise if
    /// you're authenticated as `Anybody`, because only the `BandMaster`s and the
    /// `EraseMaster` can list the locking ranges.
    #[instrument(skip(self), ret, err)]
    pub async fn get_access_control(&self) -> Result<Aces, Error> {
        Aces::load(&self.session, self.spec.ssc()).await
    }

    /// Set the new values for the MBR control object.
    #[instrument(skip(self), err)]
    pub async fn set_mbr_control(&self, mbr_control: MbrControl) -> Result<(), Error> {
        let mbr_control = MbrControl { uid: None, ..mbr_control };
        self.session.set_object(mbr_control::MBR_CONTROL, mbr_control).await.map_err(Into::into)
    }

    /// Write the `data` into the MBR table at the given `offset`.
    ///
    /// The data can be of arbitrary size. If it exceeds the device's transfer
    /// length, it will be optimally chunked and split into multiple writes.
    ///
    /// If writing any of the chunks fails, an error is returned. In this case,
    /// the `data` is partially written.
    #[instrument(skip(self, data), fields(data_len = data.len()), err)]
    pub async fn write_mbr(&self, mut offset: u64, data: &[u8]) -> Result<(), Error> {
        let outbound_properties = &self.session.properties().outbound;
        let max_method_len = outbound_properties.max_method_len();
        let max_ind_token_size = outbound_properties.max_ind_token_size.get();

        let method_call_overhead = SetBytes::HEADER_LEN + LongAtom::HEADER_LEN;
        let max_method_payload_len = max_method_len.saturating_sub(method_call_overhead).max(1);
        let max_token_payload_len = max_ind_token_size.saturating_sub(LongAtom::HEADER_LEN).max(1);
        let max_payload_len = min(max_method_payload_len, max_token_payload_len);

        for chunk in data.chunks(max_payload_len) {
            self.session.set_bytes(table_id::MBR, offset, chunk).await?;
            offset += chunk.len() as u64;
        }
        Ok(())
    }

    #[instrument(skip(self), err)]
    async fn collapse_locking_range(&self, uid: LockingRangeRef) -> Result<(), TperError> {
        let changes = LockingRange { range_length: Some(0), ..Default::default() };
        self.set_locking_range(uid, changes).await
    }

    #[instrument(skip(self), err)]
    async fn set_locking_range(&self, uid: LockingRangeRef, changes: LockingRange) -> Result<(), TperError> {
        let changes = LockingRange { uid: None, ..changes };
        self.session.set_object(uid, changes).await
    }

    /// Return the media keys that might be used for the locking range.
    ///
    /// When the current authority can read the `Locking` table, the `ActiveKey`
    /// field is returned directly. If that's not the case, the `K_AES_*` tables
    /// are probed and the 128- and 256-bit keys are returned when they exist.
    #[instrument(skip(self), ret, err)]
    async fn get_active_key(&self, locking_range: LockingRangeRef) -> Result<heapless::Vec<MediaKeyRef, 2>, TperError> {
        use MethodStatus::{InvalidParameter, NotAuthorized};

        // Attempt to get the key directly from the locking range object. This
        // is not authorized for users by default.
        match self.session.get_field(locking_range.active_key()).await {
            Ok(key) if Uid::from(key) == Uid::null() => return Ok([].into()),
            Ok(key) => return Ok([key].into()),
            Err(TperError::MethodCallFailed(NotAuthorized)) => (),
            Err(err) => return Err(err),
        };

        // Fall back to probing.
        let (candidate_128, candidate_256) =
            get_locking_range_candidate_keys(locking_range).ok_or(TperError::MethodCallFailed(InvalidParameter))?;

        let mut confirmed = heapless::Vec::<MediaKeyRef, 2>::new();
        if media_key_exists(&self.session, candidate_128.into()).await? {
            confirmed.push(candidate_128.into()).expect("at most 2 pushes");
        }
        if media_key_exists(&self.session, candidate_256.into()).await? {
            confirmed.push(candidate_256.into()).expect("at most 2 pushes");
        }

        Ok(confirmed)
    }
}

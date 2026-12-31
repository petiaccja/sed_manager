//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ops::{Add, Bound, Range};

use sed_packet::packet::{Packet, SubPacket, SubPacketKind};
use sed_packet::session_id::SessionId;
use sed_packet::token_stream::{Command, ToTokens, Tokenize, Tokenizer};
use sed_packet::{Bytes, MaxBytes, Object, ObjectRef, TableRef, TokenizeField, Uid};
use sed_spec::methods::{
    Activate, ActivateResult, Authenticate, AuthenticateResult, ByteCellBlock, CloseSession, Erase, EraseResult,
    ExtractResult, GenKey, GenKeyResult, Get, GetAcl, GetAclResult, MethodResult, MethodStatus, MgmtMethodCall,
    MgmtMethodCallParams, NextResultUntyped, NextUntyped, ObjectCellBlock, Properties, Random, RandomResult, Revert,
    RevertResult, RevertSp, RevertSpResult, SessionMethodCall, SessionMethodCallParams, SessionMethodParam as _,
    SetBytes, SetObject, SetResult, extract_method,
};
use sed_spec::objects::{
    AccessControlRef, Ace, Authority, AuthorityRef, CPin, EvalAceExpr, KAes128, KAes256, LockingInfoExt, LockingRange,
    LockingRangeRef, MbrControl, MediaKeyRef, MethodRef, SecurityProvider as SecurityProviderObj, SecurityProviderRef,
    TableDesc,
};
use sed_spec::types::{AuthMethod, LifeCycleState};
use sed_spec::uid_registry::core::shared::authority::ANYBODY;
use sed_spec::uid_registry::core::shared::invoking_id::THIS_SP;
use sed_spec::uid_registry::core::shared::table_id;
use sed_spec::uid_registry::{common, enterprise, kpio, opal_2};

use crate::internal_error::Expect;
use crate::tper::{Locking, SecurityProvider, Table, Tper};

const DATA_STORE_IDS: [TableRef; 3] = [
    opal_2::locking::table_id::DATA_STORE,
    enterprise::locking::table_id::DATA_STORE,
    kpio::key_per_io::table_id::DATA_STORE,
];

#[derive(Debug)]
pub enum Session {
    Open {
        session_id: SessionId,
        sp: SecurityProviderRef,
        capabilities: Properties,
        outbound_properties: Properties,
        authenticated: HashSet<AuthorityRef>,
        recv_buffer: VecDeque<u8>,
    },
    Closed,
}

impl Session {
    pub fn new(
        tper: &Tper,
        session_id: SessionId,
        sp_uid: SecurityProviderRef,
        capabilities: Properties,
        outbound_properties: Properties,
        authority_uid: AuthorityRef,
    ) -> Result<Self, MethodStatus> {
        let sp = tper.sp(sp_uid).ok_or(MethodStatus::InvalidParameter)?;
        let authority = sp.authority().get(&authority_uid).ok_or(MethodStatus::InvalidParameter)?;
        let class = authority.class.filter(|class| !class.is_null());
        let authenticated = std::iter::once(authority_uid).chain(class).chain(std::iter::once(ANYBODY)).collect();
        Ok(Self::Open {
            session_id,
            sp: sp_uid,
            capabilities,
            outbound_properties,
            authenticated,
            recv_buffer: VecDeque::new(),
        })
    }

    #[must_use]
    pub fn dispatch(&mut self, tper: &mut Tper, packet: Packet) -> Vec<(Packet, Vec<SecurityProviderRef>)> {
        if let Session::Open { capabilities, .. } = self {
            // The TPer SHALL abort the session if a packet exceeds the maximum
            // gross packet size (Core 5.2.2.4.1.2).
            if packet.gross_size() > capabilities.max_gross_packet_size.get() {
                return self.abort().map(|packet| (packet, vec![])).into_iter().collect();
            }
            // The TPer SHALL abort the session if a packet exceeds the maximum
            // number of sub-packets (Core 5.2.2.4.1.1).
            if packet.payload.len() > capabilities.max_subpackets.get() {
                return self.abort().map(|packet| (packet, vec![])).into_iter().collect();
            }
        }

        if let Session::Open { recv_buffer, .. } = self {
            let data_sub_packets = packet.payload.iter().filter(|sub_packet| sub_packet.kind == SubPacketKind::Data);
            for sub_packet in data_sub_packets {
                recv_buffer.extend(sub_packet.payload.iter());
            }
        };

        let mut extracted_methods = Vec::new();
        if let Self::Open { recv_buffer, .. } = self {
            loop {
                match extract_method::<SessionMethodCall>(recv_buffer) {
                    value @ ExtractResult::Ok { .. } => extracted_methods.push(value),
                    ExtractResult::NeedMoreTokens => break,
                    value => {
                        extracted_methods.push(value);
                        break;
                    }
                }
            }
        }

        extracted_methods
            .into_iter()
            .filter_map(|extract_result| match extract_result {
                ExtractResult::Ok { value, .. } => self.call(tper, value),
                ExtractResult::EndOfSession => self.close().map(|packet| (packet, vec![])),
                ExtractResult::NeedMoreTokens => None,
                ExtractResult::InvalidTokens(err) => {
                    tracing::error!(%err, "invalid tokens");
                    self.abort().map(|packet| (packet, vec![]))
                }
            })
            .collect()
    }

    fn call(&mut self, tper: &mut Tper, call: SessionMethodCall) -> Option<(Packet, Vec<SecurityProviderRef>)> {
        use SessionMethodCallParams::*;

        if let Self::Open { session_id, outbound_properties, .. } = self {
            use SecurityProvider as Sp;

            let session_id = *session_id;
            let max_method_len = outbound_properties.max_method_len();

            let invoking_id = call.invoking_id;
            let (mut result_tokens, reverted_sps) = match call.params {
                Activate(params) => make_result(self.activate(tper, invoking_id, &params)),
                Authenticate(params) => make_result(self.authenticate(tper, invoking_id, &params)),
                GenKey(params) => make_result(self.gen_key(tper, invoking_id, &params)),
                Get(params) => make_result(self.get(tper, invoking_id, &params)),
                GetAcl(params) => make_result(self.get_acl(tper, invoking_id, &params)),
                Erase(params) => make_result(self.erase(tper, invoking_id, &params)),
                Next(params) => make_result(self.next(tper, invoking_id, &params)),
                Random(params) => make_result(self.random(tper, invoking_id, &params)),
                Revert(params) => make_result_revert(self.revert(tper, invoking_id, &params)),
                RevertSp(params) => make_result_revert(self.revert_sp(tper, invoking_id, &params)),
                SetAce(p) => make_result(self.set_obj(tper, invoking_id, p, Sp::ace_mut)),
                SetAuthority(p) => make_result(self.set_obj(tper, invoking_id, p, Sp::authority_mut)),
                SetBytes(params) => make_result(self.set_bytes(tper, invoking_id, params)),
                SetCPin(p) => make_result(self.set_obj(tper, invoking_id, p, Sp::c_pin_mut)),
                SetKAes128(p) => make_result(self.set_obj_opt(tper, invoking_id, p, Sp::k_aes_128_mut)),
                SetKAes256(p) => make_result(self.set_obj_opt(tper, invoking_id, p, Sp::k_aes_256_mut)),
                SetLockingRange(p) => make_result(self.set_obj_opt(tper, invoking_id, p, Sp::locking_mut)),
                SetMbrControl(p) => make_result(self.set_obj_opt(tper, invoking_id, p, Sp::mbr_control_mut)),
                SetSecurityProvider(p) => make_result(self.set_obj_opt(tper, invoking_id, p, Sp::sp_mut)),
                SetTableDesc(p) => make_result(self.set_obj(tper, invoking_id, p, Sp::table_mut)),
            };

            if result_tokens.len() > max_method_len {
                result_tokens = MethodResult::<SetResult>(Err(MethodStatus::ResponseOverflow))
                    .to_tokens()
                    .expect("input must be valid tokens");
            }

            Some((
                session_id.assign(Packet {
                    payload: vec![SubPacket {
                        kind: SubPacketKind::Data,
                        length: std::marker::PhantomData,
                        payload: result_tokens,
                    }],
                    ..Default::default()
                }),
                reverted_sps,
            ))
        } else {
            None
        }
    }

    fn activate(&self, tper: &mut Tper, invoking_id: Uid, params: &Activate) -> Result<ActivateResult, MethodStatus> {
        use common::admin;

        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let sp_uid = SecurityProviderRef::try_from(invoking_id).map_err(|_| MethodStatus::InvalidParameter)?;
        let admin_sp = &mut tper.admin;
        let sid_pin = admin_sp.c_pin.get(&admin::c_pin::SID).expect_object("C_PIN", "SID").pin.clone();
        let sp_info = admin_sp.sp.get_mut(&sp_uid).ok_or(MethodStatus::InvalidParameter)?;
        if sp_info.life_cycle_state == Some(LifeCycleState::ManufacturedInactive) {
            sp_info.life_cycle_state = Some(LifeCycleState::Manufactured);
            let admin1_pin_ref = if sp_uid == kpio::admin::sp::KEY_PER_IO {
                kpio::key_per_io::c_pin::ADMIN.get(0).unwrap()
            } else {
                common::locking::c_pin::ADMIN.get(0).unwrap()
            };
            let sp = tper.sp_mut(sp_uid).expect_sp(sp_uid);
            let admin1_pin = sp.c_pin_mut().get_mut(&admin1_pin_ref).expect_object("C_PIN", "ADMIN1");
            admin1_pin.pin = sid_pin;
            Ok(ActivateResult)
        } else {
            Err(MethodStatus::SPDisabled)
        }
    }

    fn authenticate(
        &mut self,
        tper: &mut Tper,
        invoking_id: Uid,
        params: &Authenticate,
    ) -> Result<AuthenticateResult, MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let sp = self.this_sp(tper)?;

        let Self::Open { authenticated, .. } = self else {
            return Err(MethodStatus::Fail);
        };

        let result = authenticate(sp, params.authority, params.proof.as_ref());
        if result == Ok(AuthenticateResult::Success(true)) {
            let authority = sp.authority().get(&params.authority).ok_or(MethodStatus::InvalidParameter)?;
            let class = authority.class.filter(|class| !class.is_null());
            authenticated.extend(std::iter::once(params.authority).chain(class).chain(std::iter::once(ANYBODY)));
        }
        result
    }

    fn gen_key(&self, tper: &mut Tper, invoking_id: Uid, params: &GenKey) -> Result<GenKeyResult, MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let this_sp = self.this_sp_mut(tper)?;

        if let Some(locking_sp) = this_sp.as_any_mut().downcast_mut::<Locking>()
            && params.pin_length.is_none()
            && params.public_exponent.is_none()
            && let Ok(key_ref) = MediaKeyRef::try_from(invoking_id)
        {
            gen_new_media_key(locking_sp, key_ref)
        } else {
            Err(MethodStatus::InvalidParameter)
        }
    }

    fn get<'tper>(
        &self,
        tper: &'tper mut Tper,
        invoking_id: Uid,
        params: &Get,
    ) -> Result<GetResult<'tper>, MethodStatus> {
        // Check if permission is granted for the UID & `Get` pair at all.
        self.check_permission(tper, invoking_id, Get::METHOD_ID, [].into_iter())?;

        // Get columns if the object is valid and filter them based on permissions.
        let permitted_columns = self.permitted_columns(tper, invoking_id, Get::METHOD_ID)?;
        let sp = self.this_sp(tper)?;
        if let Ok(ObjectCellBlock { table, object, start_column, end_column }) =
            params.cell_block.clone().try_into_object(invoking_id)
        {
            match table {
                table_id::ACE => {
                    get_slice(sp.ace(), object, start_column, end_column, permitted_columns).map(GetResult::Ace)
                }
                table_id::AUTHORITY => get_slice(sp.authority(), object, start_column, end_column, permitted_columns)
                    .map(GetResult::Authority),
                table_id::C_PIN => {
                    get_slice(sp.c_pin(), object, start_column, end_column, permitted_columns).map(GetResult::CPin)
                }
                table_id::K_AES_128 => get_slice(
                    sp.k_aes_128().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::KAes128),
                table_id::K_AES_256 => get_slice(
                    sp.k_aes_256().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::KAes256),
                table_id::LOCKING => get_slice(
                    sp.locking().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::LockingRange),
                table_id::LOCKING_INFO => get_slice(
                    sp.locking_info_ext().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::LockingInfoExt),
                table_id::MBR_CONTROL => get_slice(
                    sp.mbr_control().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::MbrControl),
                table_id::SP => get_slice(
                    sp.sp().ok_or(MethodStatus::InvalidParameter)?,
                    object,
                    start_column,
                    end_column,
                    permitted_columns,
                )
                .map(GetResult::SecurityProvider),
                table_id::TABLE => {
                    get_slice(sp.table(), object, start_column, end_column, permitted_columns).map(GetResult::TableDesc)
                }
                _ => Err(MethodStatus::InvalidParameter),
            }
        } else if let Ok(ByteCellBlock { table, start_byte, end_byte }) =
            params.cell_block.clone().try_into_byte(invoking_id)
        {
            let range = unmap_bounds(start_byte.map(|x| x as usize), end_byte.map(|x| x as usize));

            let table = if table == table_id::MBR {
                sp.mbr().ok_or(MethodStatus::InvalidParameter)
            } else if DATA_STORE_IDS.contains(&table) {
                sp.data_store().ok_or(MethodStatus::InvalidParameter)
            } else {
                Err(MethodStatus::InvalidParameter)
            }?;

            let slice = table.get(range).ok_or(MethodStatus::InvalidParameter)?;
            Ok(GetResult::Bytes(Bytes(slice.into())))
        } else {
            Err(MethodStatus::InvalidParameter)
        }
    }

    fn get_acl(&self, tper: &mut Tper, invoking_id: Uid, params: &GetAcl) -> Result<GetAclResult, MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        if invoking_id == table_id::ACCESS_CONTROL.to_uid() {
            let this_sp = self.this_sp(tper)?;
            let ac = this_sp
                .access_control()
                .get(&AccessControlRef { invoking_id: params.invoking_id, method_id: params.method_id })
                .ok_or(MethodStatus::InvalidParameter)?;

            Ok(GetAclResult { acl: ac.acl.clone() })
        } else {
            Err(MethodStatus::InvalidParameter)
        }
    }

    fn erase(&self, tper: &mut Tper, invoking_id: Uid, params: &Erase) -> Result<EraseResult, MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let Ok(locking_range_ref) = LockingRangeRef::try_from(invoking_id) else {
            return Err(MethodStatus::InvalidParameter);
        };

        let Some(locking_sp) = tper.locking.as_mut() else {
            return Err(MethodStatus::InvalidParameter);
        };

        let Some(locking_range) = locking_sp.locking.get_mut(&locking_range_ref) else {
            return Err(MethodStatus::InvalidParameter);
        };
        locking_range.read_lock_enabled = Some(false);
        locking_range.write_lock_enabled = Some(false);
        locking_range.read_locked = Some(false);
        locking_range.write_locked = Some(false);
        let active_key = locking_range.active_key;

        if let Some(key_ref) = active_key {
            gen_new_media_key(locking_sp, key_ref)
                .expect("internal error: band must have valid media key in preconfig");
        }

        // The GlobalRange is Band0, owned by BandMaster0, while the `BAND`
        // UID range starts with Band1, owned by BandMaster1.
        let band_index = if locking_range_ref == enterprise::locking::locking::GLOBAL_RANGE {
            0
        } else {
            enterprise::locking::locking::BAND
                .index_of(locking_range_ref)
                .map(|index| index + 1)
                .expect("internal error: band index must be available due to preconfig")
        };
        let band_master_pin_ref = enterprise::locking::c_pin::BAND_MASTER
            .get(band_index)
            .expect("internal error: band master PIN must be present in preconfig for valid band");

        let msid_pin = tper
            .admin
            .c_pin
            .get(&enterprise::admin::c_pin::MSID)
            .expect_object("C_PIN", enterprise::admin::c_pin::MSID);
        let band_master_pin =
            locking_sp.c_pin.get_mut(&band_master_pin_ref).expect_object("C_PIN", band_master_pin_ref);
        band_master_pin.pin = msid_pin.pin.clone();

        Ok(EraseResult)
    }

    fn next(&self, tper: &mut Tper, invoking_id: Uid, params: &NextUntyped) -> Result<NextResultUntyped, MethodStatus> {
        fn list_objects<const TABLE: u64, O>(
            table: Option<&BTreeMap<ObjectRef<TABLE>, O>>,
            where_: Option<Uid>,
            count: Option<u64>,
        ) -> Result<Vec<Uid>, MethodStatus> {
            let table = table.ok_or(MethodStatus::InvalidParameter)?;

            let range = if let Some(where_) = where_ {
                let where_ = ObjectRef::<TABLE>::try_from(where_).map_err(|_| MethodStatus::InvalidParameter)?;
                if !table.contains_key(&where_) {
                    return Err(MethodStatus::InvalidParameter);
                }
                (Bound::Excluded(where_), Bound::Unbounded)
            } else {
                (Bound::Unbounded, Bound::Unbounded)
            };

            let count = count.map(|count| count as usize).unwrap_or(usize::MAX);

            Ok(table.range(range).take(count).map(|(ref_, _)| ref_.to_uid()).collect())
        }

        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let sp = self.this_sp(tper)?;
        let table = TableRef::try_from(invoking_id).map_err(|_| MethodStatus::InvalidParameter)?;

        let objects = match table {
            table_id::ACE => list_objects(Some(sp.ace()), params.where_, params.count)?,
            table_id::AUTHORITY => list_objects(Some(sp.authority()), params.where_, params.count)?,
            table_id::C_PIN => list_objects(Some(sp.c_pin()), params.where_, params.count)?,
            table_id::K_AES_128 => list_objects(sp.k_aes_128(), params.where_, params.count)?,
            table_id::K_AES_256 => list_objects(sp.k_aes_256(), params.where_, params.count)?,
            table_id::LOCKING => list_objects(sp.locking(), params.where_, params.count)?,
            table_id::MBR_CONTROL => list_objects(sp.mbr_control(), params.where_, params.count)?,
            table_id::SP => list_objects(sp.sp(), params.where_, params.count)?,
            table_id::TABLE => list_objects(Some(sp.table()), params.where_, params.count)?,
            _ => return Err(MethodStatus::InvalidParameter),
        };

        Ok(NextResultUntyped { result: objects })
    }

    fn random(&self, tper: &Tper, invoking_id: Uid, params: &Random) -> Result<RandomResult, MethodStatus> {
        use rand::prelude::*;

        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        if invoking_id == THIS_SP {
            let mut rng = rand::rng();
            let mut bytes = Vec::new();
            bytes.resize_with(params.count as usize, || rng.random());
            Ok(RandomResult { result: Bytes(bytes) })
        } else {
            Err(MethodStatus::InvalidParameter)
        }
    }

    fn revert(
        &mut self,
        tper: &mut Tper,
        invoking_id: Uid,
        params: &Revert,
    ) -> Result<(RevertResult, Vec<SecurityProviderRef>), MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let this_sp_uid = self.this_sp_uid().ok_or(MethodStatus::Fail)?;

        let sp_uid = SecurityProviderRef::try_from(invoking_id).map_err(|_| MethodStatus::InvalidParameter)?;
        let reverted_sps: Vec<_> = tper.restore_preconfig(sp_uid)?;
        if reverted_sps.contains(&this_sp_uid) {
            *self = Self::Closed;
        }
        Ok((RevertResult, reverted_sps))
    }

    fn revert_sp(
        &mut self,
        tper: &mut Tper,
        invoking_id: Uid,
        params: &RevertSp,
    ) -> Result<(RevertSpResult, Vec<SecurityProviderRef>), MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        if invoking_id != THIS_SP {
            return Err(MethodStatus::InvalidParameter);
        }
        let this_sp_uid = self.this_sp_uid().ok_or(MethodStatus::Fail)?;

        // TODO: this parameters is currently ignored. It doesn't matter much
        // for the virtual device anyways.
        let _ = params.keep_global_range_key;
        let reverted_sps = tper.restore_preconfig(this_sp_uid)?;
        *self = Self::Closed;

        Ok((RevertSpResult, reverted_sps))
    }

    fn set_obj<'tper, O, G>(
        &self,
        tper: &'tper mut Tper,
        invoking_id: Uid,
        params: SetObject<O>,
        get_table_mut: G,
    ) -> Result<SetResult, MethodStatus>
    where
        O: Object,
        <O as Object>::Ref: TryFrom<Uid> + Ord + Copy,
        Uid: From<<O as Object>::Ref>,
        G: for<'a> FnOnce(&'a mut (dyn SecurityProvider + 'tper)) -> &'a mut Table<O>,
    {
        self.set_obj_opt(tper, invoking_id, params, |sp| Some(get_table_mut(sp)))
    }

    fn set_obj_opt<'tper, O, G>(
        &self,
        tper: &'tper mut Tper,
        invoking_id: Uid,
        params: SetObject<O>,
        get_table_mut: G,
    ) -> Result<SetResult, MethodStatus>
    where
        O: Object,
        <O as Object>::Ref: TryFrom<Uid> + Ord + Copy,
        Uid: From<<O as Object>::Ref>,
        G: for<'a> FnOnce(&'a mut (dyn SecurityProvider + 'tper)) -> Option<&'a mut Table<O>>,
    {
        if let Some(values) = &params.values {
            let columns = values.active_fields();
            self.check_permission(tper, invoking_id, params.method_id(), columns.into_iter())?;
        }

        let table_uid = invoking_id
            .is_table()
            .then_some(invoking_id)
            .or(invoking_id.containing_table())
            .or(params.where_.and_then(|where_| Uid::from(where_).containing_table()));
        let object_uid = <O as Object>::Ref::try_from(invoking_id).ok().or(params.where_);
        let (Some(table_uid), Some(object_uid)) = (table_uid, object_uid) else {
            return Err(MethodStatus::InvalidParameter);
        };
        if table_uid != Uid::from(object_uid).containing_table().expect("ObjectRefs always have a containing table") {
            return Err(MethodStatus::InvalidParameter);
        }

        let sp = self.this_sp_mut(tper)?;
        let table = get_table_mut(sp).ok_or(MethodStatus::InvalidParameter)?;
        let object = table.get_mut(&object_uid).ok_or(MethodStatus::InvalidParameter)?;

        if let Some(values) = params.values {
            object.update(values);
        }

        Ok(SetResult)
    }

    fn set_bytes(&self, tper: &mut Tper, invoking_id: Uid, params: SetBytes) -> Result<SetResult, MethodStatus> {
        self.check_permission(tper, invoking_id, params.method_id(), [0].into_iter())?;

        let sp = self.this_sp_mut(tper)?;

        let table_uid = TableRef::try_from(invoking_id).map_err(|_| MethodStatus::InvalidParameter)?;
        let table = if table_uid == table_id::MBR {
            sp.mbr_mut().ok_or(MethodStatus::InvalidParameter)
        } else if DATA_STORE_IDS.contains(&table_uid) {
            sp.data_store_mut().ok_or(MethodStatus::InvalidParameter)
        } else {
            Err(MethodStatus::InvalidParameter)
        }?;

        if let Some(values) = params.values {
            let start = params.where_.map(|x| x as usize).unwrap_or(0);
            let end = start + values.0.len();
            let range = start..end;
            let slice = table.get_mut(range).ok_or(MethodStatus::InvalidParameter)?;
            slice.copy_from_slice(&values.0);
            Ok(SetResult)
        } else {
            Ok(SetResult)
        }
    }

    fn close(&mut self) -> Option<Packet> {
        if let Self::Open { session_id, .. } = self {
            let session_id = *session_id;
            *self = Self::Closed;

            let call = Command::EndOfSession;
            Some(session_id.assign(Packet {
                payload: vec![SubPacket {
                    kind: SubPacketKind::Data,
                    length: std::marker::PhantomData,
                    payload: call.to_tokens().expect_tokenize(),
                }],
                ..Default::default()
            }))
        } else {
            None
        }
    }

    fn abort(&mut self) -> Option<Packet> {
        if let Self::Open { session_id, .. } = self {
            let session_id = *session_id;
            *self = Self::Closed;

            let call = MgmtMethodCall {
                params: MgmtMethodCallParams::CloseSession(CloseSession {
                    remote_session_number: session_id.hsn,
                    local_session_number: session_id.tsn,
                }),
                status: MethodStatus::Success,
            };
            Some(SessionId::MANAGEMENT.assign(Packet {
                payload: vec![SubPacket {
                    kind: SubPacketKind::Data,
                    length: std::marker::PhantomData,
                    payload: call.to_tokens().expect_tokenize(),
                }],
                ..Default::default()
            }))
        } else {
            None
        }
    }

    pub fn this_sp_uid(&self) -> Option<SecurityProviderRef> {
        match self {
            Session::Open { sp, .. } => Some(*sp),
            Session::Closed => None,
        }
    }

    fn this_sp<'tper>(&self, tper: &'tper Tper) -> Result<&'tper dyn SecurityProvider, MethodStatus> {
        let this_sp_uid = self.this_sp_uid().ok_or(MethodStatus::Fail)?;
        Ok(tper.sp(this_sp_uid).expect_sp(this_sp_uid))
    }

    fn this_sp_mut<'tper>(&self, tper: &'tper mut Tper) -> Result<&'tper mut dyn SecurityProvider, MethodStatus> {
        let this_sp_uid = self.this_sp_uid().ok_or(MethodStatus::Fail)?;
        Ok(tper.sp_mut(this_sp_uid).expect_sp(this_sp_uid))
    }

    fn check_permission(
        &self,
        tper: &Tper,
        invoking_id: Uid,
        method_id: MethodRef,
        mut columns: impl Iterator<Item = u16>,
    ) -> Result<(), MethodStatus> {
        // If there is no entry in the `AccessControl` table, that's always denied.
        let this_sp = self.this_sp(tper)?;
        let ac_table = this_sp.access_control();
        let has_direct_acl = ac_table.contains_key(&AccessControlRef { invoking_id, method_id });
        let has_table_acl = invoking_id
            .containing_table()
            .map(|invoking_id| ac_table.contains_key(&AccessControlRef { invoking_id, method_id }))
            .unwrap_or(false);
        if !has_direct_acl && !has_table_acl {
            return Err(MethodStatus::NotAuthorized);
        }

        // If there is an entry, we check if the columns are allowed.
        let permitted_columns = self.permitted_columns(tper, invoking_id, method_id)?;
        if columns.all(|column| permitted_columns.contains(&column)) {
            Ok(())
        } else {
            Err(MethodStatus::NotAuthorized)
        }
    }

    fn permitted_columns(
        &self,
        tper: &Tper,
        invoking_id: Uid,
        method_id: MethodRef,
    ) -> Result<HashSet<u16>, MethodStatus> {
        let Self::Open { authenticated, .. } = self else {
            return Err(MethodStatus::Fail);
        };
        let this_sp = self.this_sp(tper)?;
        let ac_table = this_sp.access_control();
        let mut permitted_columns = HashSet::new();
        for invoking_id in std::iter::once(invoking_id).chain(invoking_id.containing_table()) {
            if let Some(access_control) = ac_table.get(&AccessControlRef { invoking_id, method_id }) {
                let ace_table = this_sp.ace();
                for ace_ref in &access_control.acl {
                    let ace = ace_table.get(ace_ref).expect_object("ACE", ace_ref);
                    let has_permission = ace
                        .boolean_expr
                        .as_ref()
                        .and_then(|expr| expr.eval(authenticated.iter().cloned()))
                        .unwrap_or(false);
                    if has_permission {
                        permitted_columns.extend(ace.columns.as_ref().unwrap_or(&HashSet::new()).iter().cloned());
                    }
                }
            }
        }
        Ok(permitted_columns)
    }
}

pub fn authenticate(
    sp: &dyn SecurityProvider,
    authority: AuthorityRef,
    proof: Option<&MaxBytes<32>>,
) -> Result<AuthenticateResult, MethodStatus> {
    let authority = sp.authority().get(&authority).ok_or(MethodStatus::InvalidParameter)?;
    if authority.is_class == Some(true) {
        return Err(MethodStatus::InvalidParameter);
    }

    let enabled = authority.enabled.expect("internal error: authority missing enabled");

    match authority.operation {
        Some(AuthMethod::Password) => {
            let credential = authority.credential.expect("internal error: authority missing credential");
            let c_pin_uid = credential.try_into().expect("internal error: credential must be a C_PIN");
            let c_pin = sp.c_pin().get(&c_pin_uid).expect_object("C_PIN", c_pin_uid);
            Ok(AuthenticateResult::Success(c_pin.pin.as_ref() == proof && enabled))
        }
        Some(AuthMethod::None) => Ok(AuthenticateResult::Success(enabled)),
        _ => {
            // Deny additional authorization methods.
            Err(MethodStatus::NotAuthorized)
        }
    }
}

fn gen_new_media_key(locking_sp: &mut Locking, key_ref: MediaKeyRef) -> Result<GenKeyResult, MethodStatus> {
    match key_ref {
        MediaKeyRef::Aes128(key_ref) => {
            let key = locking_sp
                .k_aes_128
                .as_mut()
                .and_then(|table| table.get_mut(&key_ref))
                .ok_or(MethodStatus::InvalidParameter)?;
            key.key = Some(random_key::<32>());
            Ok(GenKeyResult)
        }
        MediaKeyRef::Aes256(key_ref) => {
            let key = locking_sp
                .k_aes_256
                .as_mut()
                .and_then(|table| table.get_mut(&key_ref))
                .ok_or(MethodStatus::InvalidParameter)?;
            key.key = Some(random_key::<64>());
            Ok(GenKeyResult)
        }
    }
}

fn random_key<const N: usize>() -> heapless::Vec<u8, N> {
    let mut key = [0u8; N];
    rand::Fill::fill_slice(&mut key, &mut rand::rng());
    heapless::Vec::from_array(key)
}

struct ObjectSlice<'o, O> {
    object: &'o O,
    fields: HashSet<u16>,
}

impl<'o, O> Tokenize for ObjectSlice<'o, O>
where
    O: TokenizeField + Object,
{
    fn tokenize<T: Tokenizer>(&self, tokenizer: &mut T) -> Result<(), T::Error> {
        tokenizer.tokenize_list(|tokenizer| {
            for field in &self.fields {
                self.object.tokenize_field(*field, tokenizer)?;
            }
            Ok(())
        })
    }
}

fn get_slice<O: Object>(
    table: &Table<O>,
    object: Uid,
    start_column: Option<u16>,
    end_column: Option<u16>,
    permitted_columns: HashSet<u16>,
) -> Result<ObjectSlice<'_, O>, MethodStatus>
where
    O::Ref: TryFrom<Uid> + Ord,
{
    let object = table
        .get(&object.try_into().map_err(|_| MethodStatus::InvalidParameter)?)
        .ok_or(MethodStatus::InvalidParameter)?;
    let (start_field, end_field) = unmap_bounds(start_column, end_column);
    let fields = normalize_bounds(start_field, end_field, 0, O::FIELD_COUNT);
    let fields = fields.filter(|field| permitted_columns.contains(field)).collect();
    Ok(ObjectSlice { object, fields })
}

enum GetResult<'tper> {
    Ace(ObjectSlice<'tper, Ace>),
    Authority(ObjectSlice<'tper, Authority>),
    CPin(ObjectSlice<'tper, CPin>),
    KAes128(ObjectSlice<'tper, KAes128>),
    KAes256(ObjectSlice<'tper, KAes256>),
    LockingRange(ObjectSlice<'tper, LockingRange>),
    LockingInfoExt(ObjectSlice<'tper, LockingInfoExt>),
    MbrControl(ObjectSlice<'tper, MbrControl>),
    SecurityProvider(ObjectSlice<'tper, SecurityProviderObj>),
    TableDesc(ObjectSlice<'tper, TableDesc>),
    Bytes(Bytes),
}

impl Tokenize for GetResult<'_> {
    fn tokenize<T: Tokenizer>(&self, tokenizer: &mut T) -> Result<(), T::Error> {
        tokenizer.tokenize_list(|tokenizer| match self {
            GetResult::Ace(value) => value.tokenize(tokenizer),
            GetResult::Authority(value) => value.tokenize(tokenizer),
            GetResult::CPin(value) => value.tokenize(tokenizer),
            GetResult::KAes128(value) => value.tokenize(tokenizer),
            GetResult::KAes256(value) => value.tokenize(tokenizer),
            GetResult::LockingRange(value) => value.tokenize(tokenizer),
            GetResult::LockingInfoExt(value) => value.tokenize(tokenizer),
            GetResult::MbrControl(value) => value.tokenize(tokenizer),
            GetResult::SecurityProvider(value) => value.tokenize(tokenizer),
            GetResult::TableDesc(value) => value.tokenize(tokenizer),
            GetResult::Bytes(value) => value.tokenize(tokenizer),
        })
    }
}

fn unmap_bounds<T>(start: Option<T>, end: Option<T>) -> (Bound<T>, Bound<T>) {
    let start = match start {
        None => Bound::Unbounded,
        Some(x) => Bound::Included(x),
    };
    let end = match end {
        None => Bound::Unbounded,
        Some(x) => Bound::Included(x),
    };
    (start, end)
}

fn normalize_bounds<T: Add<T, Output = T> + From<u8>>(start: Bound<T>, end: Bound<T>, min: T, max: T) -> Range<T> {
    let start = match start {
        Bound::Included(x) => x,
        Bound::Excluded(x) => x + T::from(1u8),
        Bound::Unbounded => min,
    };

    let end = match end {
        Bound::Included(x) => x + T::from(1u8),
        Bound::Excluded(x) => x,
        Bound::Unbounded => max,
    };

    start..end
}

fn make_result<ResultList: Tokenize>(
    result_list: Result<ResultList, MethodStatus>,
) -> (Vec<u8>, Vec<SecurityProviderRef>) {
    (MethodResult(result_list).to_tokens().expect_serialize(), vec![])
}

fn make_result_revert<ResultList: Tokenize>(
    result_list: Result<(ResultList, Vec<SecurityProviderRef>), MethodStatus>,
) -> (Vec<u8>, Vec<SecurityProviderRef>) {
    match result_list {
        Ok((result_list, revert_list)) => (MethodResult(Ok(result_list)).to_tokens().expect_serialize(), revert_list),
        Err(err) => (MethodResult::<ResultList>(Err(err)).to_tokens().expect_serialize(), vec![]),
    }
}

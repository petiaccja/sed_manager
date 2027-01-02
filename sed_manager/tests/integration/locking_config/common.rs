//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

//! Helpers shared by the tests of the locking configuration.

use std::sync::Arc;

use sed_async::TokioRuntime;
use sed_manager::{DeviceSpec, Error, LockingConfigSession, SetupSession};
use sed_packet::com_id::ComIdExt;
use sed_spec::objects::{AceRef, AuthorityRef, CPinRef, LockingRangeRef};
use sed_spec::ssc::Ssc;
use sed_spec::types::AceOperand;
use sed_spec::uid_registry::common::locking;
use sed_spec::uid_registry::core::shared::authority::ANYBODY;
use sed_spec::uid_registry::enterprise;
use sed_tper::Tper;
use sed_virtual_device::credentials::NEW_PASSWORD;
use sed_virtual_device::{BASE_COM_ID, VirtualDevice};

pub async fn setup_tper(ssc: Ssc) -> Tper {
    let (tper, _device) = setup(ssc).await;
    tper
}

pub async fn setup(ssc: Ssc) -> (Tper, Arc<VirtualDevice>) {
    let runtime = TokioRuntime::current().unwrap();
    let device = Arc::new(VirtualDevice::with_ssc(ssc));
    let tper = Tper::connect(BASE_COM_ID, ComIdExt(0), None, device.clone(), &runtime);
    let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();
    let setup_session = SetupSession::new(&tper, spec);

    setup_session.take_ownership(NEW_PASSWORD).await.unwrap();
    if ssc.activate_supported() {
        setup_session.activate_secondary_sp(NEW_PASSWORD).await.unwrap();
    }

    (tper, device)
}

pub fn editing_authority(ssc: Ssc) -> AuthorityRef {
    match ssc {
        Ssc::Enterprise => enterprise::locking::authority::BAND_MASTER.get(1).unwrap(),
        _ => locking::authority::ADMIN.get(0).unwrap(),
    }
}

pub fn erasing_authority(ssc: Ssc) -> AuthorityRef {
    match ssc {
        Ssc::Enterprise => enterprise::locking::authority::ERASE_MASTER,
        _ => locking::authority::ADMIN.get(0).unwrap(),
    }
}

pub async fn login_for_editing(tper: &Tper) -> Result<LockingConfigSession, Error> {
    let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();
    let ssc = spec.ssc();
    let authority = editing_authority(ssc);
    LockingConfigSession::login(tper, spec, authority, Some(NEW_PASSWORD)).await
}

pub async fn login_for_erase(tper: &Tper) -> Result<LockingConfigSession, Error> {
    let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();
    let ssc = spec.ssc();
    let authority = erasing_authority(ssc);
    LockingConfigSession::login(tper, spec, authority, Some(NEW_PASSWORD)).await
}

pub async fn login_as_user(tper: &Tper, index: usize) -> Result<LockingConfigSession, Error> {
    let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();
    let authority = user_uid(index);
    LockingConfigSession::login(tper, spec, authority, Some(NEW_PASSWORD)).await
}

pub async fn login_as_anybody(tper: &Tper) -> Result<LockingConfigSession, Error> {
    let spec = DeviceSpec::try_new(tper.discover_current().await.unwrap()).unwrap();
    LockingConfigSession::login(tper, spec, ANYBODY, None).await
}

pub fn enable_user(device: &VirtualDevice, index: usize) {
    device.modify(|tper| {
        if tper.ssc != Ssc::Enterprise {
            let locking = tper.locking.as_mut().unwrap();
            let user1 = locking.authority.get_mut(&user_uid(index)).unwrap();
            user1.enabled = Some(true);
            let user1_pin_ref = CPinRef::try_from(user1.credential.unwrap()).unwrap();
            let user1_pin = locking.c_pin.get_mut(&user1_pin_ref).unwrap();
            user1_pin.pin = Some(NEW_PASSWORD);
        }
    });
}

/// Overwrite the expression of an ACE of the locking SP, bypassing access control.
pub fn set_device_ace(device: &VirtualDevice, ace: AceRef, expr: Vec<AceOperand>) {
    device.modify(|tper| {
        let locking_sp = tper.locking.as_mut().unwrap();
        locking_sp.ace.get_mut(&ace).unwrap().boolean_expr = Some(expr);
    });
}

/// Turn the device into one without shadow MBR support.
pub fn remove_mbr(device: &VirtualDevice) {
    device.modify(|tper| {
        let locking_sp = tper.locking.as_mut().unwrap();
        locking_sp.mbr = None;
        locking_sp.mbr_control = None;
    });
}

pub fn range_uid(index: usize) -> LockingRangeRef {
    locking::locking::RANGE.get(index).unwrap()
}

pub fn user_uid(index: usize) -> AuthorityRef {
    locking::authority::USER.get(index).unwrap()
}

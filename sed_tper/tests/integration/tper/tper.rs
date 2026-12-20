//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::sync::Arc;

use googletest::assert_that;
use googletest::matchers::*;
use sed_async::TokioRuntime;
use sed_packet::com_id::ComIdExt;
use sed_packet::com_id_request::ComIdState;
use sed_packet::discovery::{GeometryDescriptor, LockingDescriptor, TperDescriptor};
use sed_spec::ssc::Ssc;
use sed_spec::uid_registry::common;
use sed_telemetry::with_tracing;
use sed_tper::{Error, Tper};
use sed_virtual_device::{BASE_COM_ID, VirtualDevice};
use tracing::instrument;

/// Connect to the `device` on its base ComID.
fn connect(device: &Arc<VirtualDevice>) -> Tper {
    let runtime = TokioRuntime::current().unwrap();
    Tper::connect(BASE_COM_ID, ComIdExt(0), None, device.clone(), &runtime)
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn discovery() {
    let device = VirtualDevice::with_ssc(Ssc::OpalV2);
    let discovery = Tper::discover(&device).await.unwrap();
    assert!(discovery.get::<TperDescriptor>().is_some(), "discovery: {discovery:?}");
    assert!(discovery.get::<LockingDescriptor>().is_some(), "discovery: {discovery:?}");
    assert!(discovery.get::<GeometryDescriptor>().is_some(), "discovery: {discovery:?}");
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn verify_com_id_valid_base() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.verify_com_id_valid(BASE_COM_ID, ComIdExt(0)).await;
    let expected = ComIdState::Issued;
    assert_eq!(result, Ok(expected));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn verify_com_id_valid_incorrent_id() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.verify_com_id_valid(BASE_COM_ID + 1, ComIdExt(0)).await;
    let expected = ComIdState::Inactive;
    assert_eq!(result, Ok(expected));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn verify_com_id_valid_incorrent_ext() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.verify_com_id_valid(BASE_COM_ID, ComIdExt(1)).await;
    let expected = ComIdState::Invalid;
    assert_eq!(result, Ok(expected));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn stack_reset_base() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.stack_reset(BASE_COM_ID, ComIdExt(0)).await;
    assert_eq!(result, Ok(()));
    // Do another reset just to see that the base ComId was left intact.
    let result = tper.stack_reset(BASE_COM_ID, ComIdExt(0)).await;
    assert_eq!(result, Ok(()));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn stack_reset_session_killed() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let session = tper.start_session(common::admin::sp::ADMIN, None, None).await.unwrap();
    assert_eq!(session.is_open().await, true);
    tper.stack_reset(BASE_COM_ID, ComIdExt(0)).await.unwrap();
    assert_eq!(session.is_open().await, false);
    assert_that!(session.close().await, err(eq(&Error::Closed)));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn stack_reset_incorrect_id() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.stack_reset(BASE_COM_ID + 1, ComIdExt(0)).await;
    assert_eq!(result, Err(Error::StackResetFailed));
}

#[instrument]
#[tokio::test]
#[with_tracing]
async fn stack_reset_incorrect_ext() {
    let device = Arc::new(VirtualDevice::with_ssc(Ssc::OpalV2));
    let tper = connect(&device);
    let result = tper.stack_reset(BASE_COM_ID, ComIdExt(1)).await;
    assert_eq!(result, Err(Error::StackResetFailed));
}

//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::any::Any;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

pub trait Runtime {
    type JoinHandle<T>: Future<Output = Result<T, JoinError>>;
    type Timer: Timer;

    fn block_on<F>(&self, f: F) -> F::Output
    where
        F: Future + Send + 'static,
        F::Output: Send;

    fn spawn<F>(&self, f: F) -> Self::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static;

    fn timer(&self) -> Self::Timer;
}

pub trait Timer: Send + Sync + 'static {
    type Sleep: Future<Output = ()> + Send + 'static;
    type SleepUntil: Future<Output = ()> + Send + 'static;

    fn sleep(&self, duration: Duration) -> Self::Sleep;

    fn sleep_until(&self, time: Instant) -> Self::SleepUntil;

    fn timeout<F>(&self, duration: Duration, future: F) -> TimeoutAt<F, Self::Sleep>
    where
        F: Future,
    {
        TimeoutAt { future, sleep: self.sleep(duration) }
    }

    fn timeout_at<F>(&self, time: Instant, future: F) -> TimeoutAt<F, Self::SleepUntil>
    where
        F: Future,
    {
        TimeoutAt { future, sleep: self.sleep_until(time) }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error("the task was cancelled")]
    Cancelled,
    #[error("the task panicked: {}", 0)]
    Panicked(Box<dyn Any + Send + 'static>),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("timed out")]
pub struct TimeoutError;

#[pin_project::pin_project]
pub struct TimeoutAt<F: Future, S: Future<Output = ()>> {
    #[pin]
    future: F,
    #[pin]
    sleep: S,
}

impl<F: Future, S: Future<Output = ()>> Future for TimeoutAt<F, S> {
    type Output = Result<F::Output, TimeoutError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let projected = self.project();
        if let Poll::Ready(output) = projected.future.poll(cx) {
            Poll::Ready(Ok(output))
        } else if let Poll::Ready(()) = projected.sleep.poll(cx) {
            Poll::Ready(Err(TimeoutError))
        } else {
            Poll::Pending
        }
    }
}

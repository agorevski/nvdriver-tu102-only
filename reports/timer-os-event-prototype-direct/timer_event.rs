//! Owned Linux OS-event registration for original059564. The typed parent GPU
//! replaces NVOC's timer-parent cast; no event/list or hardware readiness is
//! inferred. The real list/dispatch owner remains a required unsafe provider.
use crate::{
    gpu::GpuLease,
    nano_timer::{self, NanoTimer},
};
use core::{
    marker::PhantomData,
    mem::ManuallyDrop,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{
    bringup::ExecutedStatus,
    timer::load::{self, OsRelative},
};
const INVALID: NvStatus = NvStatus(0x40);
const QUEUED: u32 = 4;
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}
/// # Safety
/// Both callback methods run in hrtimer context and must not sleep, unwind,
/// destroy the event, synchronously cancel it, or drop its final dependencies.
/// remove_from_active_list really unlinks this event under the actual list lock
/// BEFORE invoke; unavailable ownership must return Err. invoke executes the
/// actual non-null callback and may update the atomic flags. It retains/joins
/// separately queued work independently of this hrtimer. detach runs in process
/// context, prevents further dispatch and removes every external event reference;
/// it is retryable/idempotent and must not wait under a callback-required lock.
/// Flag changes/scheduling cooperate with the caller's actual timer serialization.
/// No absent list/dispatch provider may report successful execution.
pub unsafe trait Dispatch: Sync + 'static {
    fn remove_from_active_list(&self) -> Result<(), NvStatus>;
    fn invoke(&self, event: &Fields);
    fn detach(&self) -> Result<(), NvStatus>;
}
pub trait Diagnostics {
    fn event_diagnostic(&mut self, event: load::Diagnostic) -> Result<(), NvStatus>;
}
pub struct Source {
    gpu: GpuLease,
    id: u64,
}
impl Source {
    /// Creates an owned software OS-event parent only. Hardware timer state,
    /// interrupt configuration, active lists and boot remain separate owners.
    pub fn new(gpu: GpuLease) -> Result<Self, (i32, GpuLease)> {
        if let Err(e) = gpu.identity() {
            return Err((e, gpu));
        }
        let id = match NEXT_SOURCE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        {
            Ok(id) => id,
            Err(_) => return Err((-75, gpu)),
        };
        Ok(Self { gpu, id })
    }
    pub fn create<C: Dispatch>(
        &self,
        flags: u32,
        period_ns: u64,
        dispatch: C,
    ) -> Result<Event<C>, CreateFailure<C>> {
        let gpu = match self.gpu.try_clone() {
            Ok(g) => g,
            Err(e) => {
                return Err(CreateFailure {
                    error: Error::Os(e),
                    dispatch,
                    gpu: None,
                })
            }
        };
        let callback = CallbackState {
            fields: Fields {
                flags: AtomicU32::new(flags),
                period_ns: AtomicU64::new(period_ns),
                started_ns: AtomicU64::new(0),
            },
            failure: AtomicU64::new(0),
            dispatch,
        };
        // The owned Dispatch contract supplies actual list lifetime, dispatch,
        // removal and non-sleeping callback serialization; no borrowed payload.
        match unsafe { NanoTimer::create(gpu, callback) } {
            Ok(timer) => Ok(Event {
                source: self.id,
                timer: Some(ManuallyDrop::new(timer)),
            }),
            Err(failure) => {
                let nano_timer::CreateFailure {
                    error,
                    callback,
                    gpu,
                } = failure;
                let dispatch = callback.dispatch;
                Err(CreateFailure {
                    error: Error::Os(error),
                    dispatch,
                    gpu: Some(gpu),
                })
            }
        }
    }
}
/// Atomic metadata of the actual stable callback payload. The owning timer's
/// serialization still governs compound scheduling/list operations.
pub struct Fields {
    flags: AtomicU32,
    period_ns: AtomicU64,
    started_ns: AtomicU64,
}
impl Fields {
    pub fn flags(&self) -> u32 {
        self.flags.load(Ordering::Acquire)
    }
    pub fn set_flags(&self, value: u32) {
        self.flags.store(value, Ordering::Release);
    }
    pub fn period_ns(&self) -> u64 {
        self.period_ns.load(Ordering::Acquire)
    }
    pub fn set_period_ns(&self, value: u64) {
        self.period_ns.store(value, Ordering::Release);
    }
    pub fn started_ns(&self) -> u64 {
        self.started_ns.load(Ordering::Acquire)
    }
    pub fn set_started_ns(&self, value: u64) {
        self.started_ns.store(value, Ordering::Release);
    }
}
struct CallbackState<C: Dispatch> {
    fields: Fields,
    failure: AtomicU64,
    dispatch: C,
}
unsafe impl<C: Dispatch> nano_timer::Callback for CallbackState<C> {
    fn fire(&self) {
        if let Err(e) = self.dispatch.remove_from_active_list() {
            self.failure
                .store((1u64 << 32) | u64::from(e.0), Ordering::Release);
            return;
        }
        self.dispatch.invoke(&self.fields);
        // Original059566 clears bit2 AFTER callback mutation; it does not
        // pre-clear the event before invoke. Atomic RMW preserves other flags.
        self.fields.flags.fetch_and(!QUEUED, Ordering::AcqRel);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Os(i32),
    Service(NvStatus),
    State,
    Context,
}
pub struct CreateFailure<C> {
    pub error: Error,
    pub dispatch: C,
    // Declared after dispatch so a failed-create destructor retains its pin.
    pub gpu: Option<GpuLease>,
}
#[must_use = "detach event references and synchronously close before GPU teardown"]
pub struct Event<C: Dispatch> {
    source: u64,
    timer: Option<ManuallyDrop<NanoTimer<CallbackState<C>>>>,
}
pub struct EventRef<'a, C: Dispatch> {
    event: &'a Event<C>,
}
pub struct HandleRef<'a, C: Dispatch> {
    source: u64,
    timer: &'a NanoTimer<CallbackState<C>>,
}
impl<C: Dispatch> Event<C> {
    pub fn reference(&self) -> EventRef<'_, C> {
        EventRef { event: self }
    }
    pub fn fields(&self) -> Result<&Fields, Error> {
        Ok(&self
            .timer
            .as_ref()
            .ok_or(Error::State)?
            .callback()
            .map_err(Error::Os)?
            .fields)
    }
    pub fn dispatch(&self) -> Result<&C, Error> {
        Ok(&self
            .timer
            .as_ref()
            .ok_or(Error::State)?
            .callback()
            .map_err(Error::Os)?
            .dispatch)
    }
    pub fn flags(&self) -> Result<u32, Error> {
        Ok(self.fields()?.flags())
    }
    pub fn callback_failure(&self) -> Result<Option<NvStatus>, Error> {
        let value = self
            .timer
            .as_ref()
            .ok_or(Error::State)?
            .callback()
            .map_err(Error::Os)?
            .failure
            .load(Ordering::Acquire);
        Ok((value != 0).then_some(NvStatus(value as u32)))
    }
    pub fn close(&mut self) -> Result<(), Error> {
        let Some(timer) = self.timer.as_mut() else {
            return Ok(());
        };
        if !unsafe { nv_rs_clock_store_process_context() } {
            return Err(Error::Context);
        }
        timer
            .callback()
            .map_err(Error::Os)?
            .dispatch
            .detach()
            .map_err(Error::Service)?;
        timer.close().map_err(Error::Os)?;
        // Only after detach AND callback join. A failed detach/close leaves the
        // entire actual registration, dispatch payload and GPU pin intact.
        if let Some(timer) = self.timer.take() {
            drop(ManuallyDrop::into_inner(timer));
        }
        Ok(())
    }
}
impl<C: Dispatch> Drop for Event<C> {
    fn drop(&mut self) {
        // A failed close must NOT run NanoTimer's automatic destructor: an
        // external active-list reference may still name its callback payload.
        // ManuallyDrop deliberately retains the full graph in that case.
        let _ = self.close();
    }
}
/// Backend for the exact original relative helper. Event/handle tokens borrow
/// real registrations and prevent concurrent destruction. No raw handle enters.
pub struct Relative<'a, C: Dispatch, D: Diagnostics> {
    source: &'a Source,
    diagnostics: &'a mut D,
    event: PhantomData<C>,
}
impl<'a, C: Dispatch, D: Diagnostics> Relative<'a, C, D> {
    /// # Safety
    /// Caller holds the actual timer/event/list synchronization through the
    /// entire helper. Dispatch cooperates with it, including callback rearming;
    /// hrtimer start is allowed from IRQ context but cancellation is not.
    pub unsafe fn new(source: &'a Source, diagnostics: &'a mut D) -> Self {
        Self {
            source,
            diagnostics,
            event: PhantomData,
        }
    }
}
impl<'a, C: Dispatch, D: Diagnostics> OsRelative for Relative<'a, C, D> {
    type Event = EventRef<'a, C>;
    type Gpu = &'a GpuLease;
    type Handle = HandleRef<'a, C>;
    fn resolve_timer_gpu(&mut self) -> Result<Self::Gpu, NvStatus> {
        self.source.gpu.identity().map_err(|_| INVALID)?;
        Ok(&self.source.gpu)
    }
    fn os_handle(&mut self, event: &Self::Event) -> Result<Option<Self::Handle>, NvStatus> {
        if event.event.source != self.source.id {
            return Err(INVALID);
        }
        Ok(event.event.timer.as_ref().map(|t| HandleRef {
            source: event.event.source,
            timer: t,
        }))
    }
    fn start_nano_timer(
        &mut self,
        gpu: &Self::Gpu,
        handle: &Self::Handle,
        ns: core::num::NonZeroU64,
    ) -> Result<ExecutedStatus, NvStatus> {
        if handle.source != self.source.id || !gpu.same_owner(&self.source.gpu) {
            return Err(INVALID);
        }
        // Actual Linux049822 returns executedNV_OK. A replacement OS failure
        // is unavailable execution and cannot be invented as an inner status.
        if handle
            .timer
            .callback()
            .map_err(|_| INVALID)?
            .failure
            .load(Ordering::Acquire)
            != 0
        {
            return Err(INVALID);
        }
        handle.timer.start_relative(ns.get()).map_err(|_| INVALID)?;
        Ok(ExecutedStatus::completed(NvStatus::OK))
    }
    fn event_flags(&mut self, event: &Self::Event) -> Result<u32, NvStatus> {
        if event.event.source != self.source.id {
            return Err(INVALID);
        }
        event.event.flags().map_err(|_| INVALID)
    }
    fn set_event_flags(&mut self, event: &Self::Event, flags: u32) -> Result<(), NvStatus> {
        if event.event.source != self.source.id {
            return Err(INVALID);
        }
        event
            .event
            .timer
            .as_ref()
            .ok_or(INVALID)?
            .callback()
            .map_err(|_| INVALID)?
            .fields
            .set_flags(flags);
        Ok(())
    }
    fn diagnostic(&mut self, event: load::Diagnostic) -> Result<(), NvStatus> {
        self.diagnostics.event_diagnostic(event)
    }
}

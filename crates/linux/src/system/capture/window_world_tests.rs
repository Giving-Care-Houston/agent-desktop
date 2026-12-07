use crate::system::x11::stacking::types::StackingSnapshot;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_desktop_core::{AdapterError, Deadline, DisplayInfo, ErrorCode, WindowInfo};

use crate::system::window::native_correlation::NativeCorrelation;
use crate::system::window::surface_state::SurfaceState;
use crate::system::x11::stacking::types::StackingSource;
use crate::system::x11::{ClientList, X11Read};

pub(crate) struct Seq<T> {
    items: Mutex<(Vec<T>, usize)>,
}

impl<T: Clone> Seq<T> {
    pub(crate) fn of(items: Vec<T>) -> Self {
        Self {
            items: Mutex::new((items, 0)),
        }
    }

    pub(crate) fn next(&self) -> T {
        let mut guard = self.items.lock().expect("sequence lock");
        let at = guard.1.min(guard.0.len() - 1);
        guard.1 += 1;
        guard.0[at].clone()
    }

    pub(crate) fn set(&self, items: Vec<T>) {
        *self.items.lock().expect("sequence lock") = (items, 0);
    }
}

pub(crate) struct FakeStacking {
    pub(crate) reads: Seq<X11Read<StackingSnapshot>>,
    pub(crate) per_target: Mutex<HashMap<u32, X11Read<StackingSnapshot>>>,
    pub(crate) clients: Mutex<X11Read<ClientList>>,
    pub(crate) read_count: AtomicUsize,
}

impl StackingSource for FakeStacking {
    fn read_within(&self, target_client: u32, _deadline: Deadline) -> X11Read<StackingSnapshot> {
        self.read_count.fetch_add(1, Ordering::SeqCst);
        match self
            .per_target
            .lock()
            .expect("per target lock")
            .get(&target_client)
        {
            Some(read) => read.clone(),
            None => self.reads.next(),
        }
    }

    fn clients_within(&self, _deadline: Deadline) -> X11Read<ClientList> {
        self.clients.lock().expect("clients lock").clone()
    }
}

pub(crate) struct FakeLookup {
    pub(crate) resolved: Seq<Option<WindowInfo>>,
    pub(crate) correlations: Seq<X11Read<NativeCorrelation>>,
    pub(crate) displays: Seq<Option<Vec<DisplayInfo>>>,
    pub(crate) calls: AtomicUsize,
}

impl FakeLookup {
    pub(crate) fn read_window(
        &self,
        _window: &WindowInfo,
        _deadline: Deadline,
    ) -> Result<(WindowInfo, SurfaceState), AdapterError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let window = self
            .resolved
            .next()
            .ok_or_else(|| AdapterError::new(ErrorCode::WindowNotFound, "The window is gone"))?;
        Ok((window, SurfaceState::unread(self.correlations.next())))
    }

    pub(crate) fn read_displays(
        &self,
        _deadline: Deadline,
    ) -> Result<Vec<DisplayInfo>, AdapterError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.displays
            .next()
            .ok_or_else(|| AdapterError::internal("displays unavailable"))
    }
}

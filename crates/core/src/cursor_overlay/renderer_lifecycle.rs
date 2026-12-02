//! The life of one cursor overlay renderer, from the first spawn decision to
//! the answer a caller reports as `rendered`.
//!
//! Each event names one observation the caller made. `SpawnStarted`: the
//! operating system started the process. `PeerVerified`: the endpoint that
//! answered belongs to the process that was started, or to a client-checked
//! image and user. `FrameAcknowledged`: that renderer answered a control with
//! its acknowledgement, which it sends only after it has committed its frame.
//! The state `Drawn` means exactly that, not that a pixel was read back from
//! the screen.
//!
//! `Drawn` is the only state that reports a rendered overlay, and it is
//! reachable only through the whole sequence. Any event that arrives out of
//! that order, and any refusal, rejection or elapsed deadline, ends in
//! `Failed`, so a path that skipped a step cannot claim a drawn overlay.

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RendererState {
    NotStarted,
    Spawned,
    PeerVerified,
    Drawn,
    Failed,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RendererEvent {
    SpawnRefused,
    SpawnStarted,
    PeerVerified,
    PeerRejected,
    FrameAcknowledged,
    DeadlineElapsed,
}

impl RendererState {
    pub fn on(self, event: RendererEvent) -> Self {
        use RendererEvent as E;
        use RendererState as S;
        match (self, event) {
            (S::NotStarted, E::SpawnStarted) => S::Spawned,
            (S::Spawned, E::PeerVerified) => S::PeerVerified,
            (S::PeerVerified, E::FrameAcknowledged) => S::Drawn,
            (S::Drawn, _) => S::Drawn,
            _ => S::Failed,
        }
    }

    pub fn is_rendered(self) -> bool {
        self == Self::Drawn
    }
}

#[cfg(test)]
#[path = "renderer_lifecycle_tests.rs"]
mod tests;

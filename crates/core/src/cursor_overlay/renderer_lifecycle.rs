//! The life of one cursor overlay renderer, from the first spawn decision to
//! the answer a caller reports as `rendered`.
//!
//! `Drawn` is the only state that reports a rendered overlay, and it is
//! reachable only through the whole sequence: a renderer that was started, a
//! peer that was verified as ours, and a draw the renderer confirmed. Any
//! event that arrives out of that order, and any refusal, rejection or
//! elapsed deadline, ends in `Failed`, so a path that skipped a step cannot
//! claim a drawn overlay.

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
    DrawConfirmed,
    DeadlineElapsed,
}

impl RendererState {
    pub fn on(self, event: RendererEvent) -> Self {
        use RendererEvent as E;
        use RendererState as S;
        match (self, event) {
            (S::NotStarted, E::SpawnStarted) => S::Spawned,
            (S::Spawned, E::PeerVerified) => S::PeerVerified,
            (S::PeerVerified, E::DrawConfirmed) => S::Drawn,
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

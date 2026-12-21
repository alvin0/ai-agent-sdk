//! Admission and cleanup state for the host's provider registration effects.

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Setup,
    Sealed,
    Cleanup,
}

#[derive(Default)]
pub struct Activation {
    phase: Phase,
    committed: bool,
}

impl Activation {
    pub fn can_setup(&self) -> bool {
        self.phase == Phase::Setup
    }

    pub fn can_dispose(&self) -> bool {
        self.phase != Phase::Sealed
    }

    pub fn seal(&mut self) {
        self.phase = Phase::Sealed;
    }

    pub fn commit(&mut self) {
        self.committed = true;
    }

    pub fn begin_cleanup(&mut self) -> u8 {
        if self.phase == Phase::Cleanup {
            return 0;
        }
        self.phase = Phase::Cleanup;
        if self.committed { 2 } else { 1 }
    }
}

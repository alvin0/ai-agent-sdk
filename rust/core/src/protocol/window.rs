use super::{Admission, ChunkKind, StreamAdmission, WINDOW_BYTE_RADIX};

pub struct WindowedAdmission {
    core: StreamAdmission,
    windowed: bool,
    available_events: f64,
    available_bytes: f64,
    pending_events: f64,
    pending_bytes: f64,
}

impl WindowedAdmission {
    pub fn new(events: f64, bytes: f64) -> Self {
        Self {
            core: StreamAdmission::new(events, bytes),
            windowed: window_limit(events) && window_limit(bytes),
            available_events: 0.0,
            available_bytes: 0.0,
            pending_events: 0.0,
            pending_bytes: 0.0,
        }
    }

    pub fn check(&mut self, bytes: f64) -> f64 {
        if !self.windowed {
            return f64::from(self.core.check(bytes) as u32);
        }
        if self.available_events > 0.0 && bytes <= self.available_bytes {
            self.available_events -= 1.0;
            self.available_bytes -= bytes;
            self.pending_events += 1.0;
            self.pending_bytes += bytes;
            return f64::from(Admission::Publish as u32);
        }
        let window = self
            .core
            .check_window(self.pending_events + 1.0, self.pending_bytes + bytes);
        self.pending_events = 0.0;
        self.pending_bytes = 0.0;
        if window < 0.0 {
            self.available_events = 0.0;
            self.available_bytes = 0.0;
            return -window;
        }
        self.available_events = (window / WINDOW_BYTE_RADIX).floor();
        self.available_bytes = window % WINDOW_BYTE_RADIX;
        f64::from(Admission::Publish as u32)
    }

    pub fn is_closed(&mut self, key: f64) -> bool {
        self.core.observe(ChunkKind::BlockDelta, Some(key)) == Admission::Suppress
    }

    pub fn close(&mut self, key: f64) {
        self.core.observe(ChunkKind::BlockEnd, Some(key));
    }

    pub fn finish(&mut self) {
        self.core.observe(ChunkKind::Finish, None);
        self.available_events = 0.0;
    }
}

fn window_limit(limit: f64) -> bool {
    limit == f64::INFINITY || (limit.fract() == 0.0 && limit.abs() <= 9_007_199_254_740_991.0)
}

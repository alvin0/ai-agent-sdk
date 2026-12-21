//! The durable journal stores ordered host payload slots and their accounting.
use std::collections::VecDeque;

#[derive(Default)]
pub struct Journal {
    payload_slots: Vec<u32>,
    generation: u32,
    stored_bytes: f64,
    images: VecDeque<(u32, u32)>,
    retained: u32,
    request: (f64, f64),
    persisted: (f64, f64),
}

impl Journal {
    pub fn commit(&mut self, replacements: &[u8], stored_bytes: f64) {
        let first = self.len();
        let added = u32::try_from(replacements.len()).unwrap_or(u32::MAX);
        self.payload_slots.extend(first..first.saturating_add(added));
        self.generation += u32::try_from(replacements.iter().filter(|&&flag| flag != 0).count()).unwrap_or(u32::MAX);
        self.stored_bytes = stored_bytes;
    }

    pub fn len(&self) -> u32 {
        u32::try_from(self.payload_slots.len()).unwrap_or(u32::MAX)
    }

    pub fn is_empty(&self) -> bool {
        self.payload_slots.is_empty()
    }

    pub fn payload_slots(&self) -> &[u32] {
        &self.payload_slots
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn stored_bytes(&self) -> f64 {
        self.stored_bytes
    }

    pub fn subtract_bytes(&mut self, delta: f64) {
        self.stored_bytes -= delta;
    }

    pub fn reset_images(&mut self) {
        self.images.clear();
        self.retained = 0;
    }

    pub fn add_images(&mut self, first: u32, counts: &[u32], persist: bool) {
        for (seq, &count) in (first..).zip(counts) {
            self.retained = self.retained.saturating_add(count);
            if persist && count != 0 {
                self.images.push_back((seq, count));
            }
        }
    }

    pub fn stored_image_plan(&self, mut count: u32) -> Vec<u32> {
        let mut slots = Vec::new();
        for &(seq, available) in &self.images {
            if count == 0 {
                break;
            }
            let remove = count.min(available);
            slots.extend([seq, remove]);
            count -= remove;
        }
        slots
    }

    pub fn remove_images(&mut self, mut count: u32) {
        while count > 0 {
            let Some((_, available)) = self.images.front_mut() else {
                break;
            };
            let remove = count.min(*available);
            count -= remove;
            self.retained -= remove;
            *available -= remove;
            if *available == 0 {
                self.images.pop_front();
            }
        }
    }

    pub fn retain_metrics(&mut self, persisted: bool, count: f64, bytes: f64) {
        let pair = if persisted {
            &mut self.persisted
        } else {
            &mut self.request
        };
        pair.0 += count;
        pair.1 += bytes;
    }

    pub fn image_metrics(&self) -> [f64; 5] {
        [
            f64::from(self.retained),
            self.request.0,
            self.request.1,
            self.persisted.0,
            self.persisted.1,
        ]
    }
}

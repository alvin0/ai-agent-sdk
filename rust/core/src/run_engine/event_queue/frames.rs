use super::{Admission, Body, Delivery, EncodedEvents, EventQueue, Fault, Serialize, WireFault, packet_bytes};
impl EventQueue {
    // Until the first constrained batch we keep at most 64 KiB of
    // unacknowledged JSON. Recover each width once, in publication order,
    // without rebuilding public events or replaying them to the reader.
    fn restore_widths(&mut self) -> Result<usize, WireFault> {
        if let Some(bytes) = self.exact_bytes {
            if self.charges.is_empty() && self.stored_count > 0 {
                self.charges.push_back((self.stored_count, bytes));
            }
            return Ok(bytes);
        }
        let mut bytes = 0usize;
        for batch in [self.unacknowledged.take(), self.current.take()].into_iter().flatten() {
            let rows: Vec<&serde_json::value::RawValue> =
                serde_json::from_str(batch.as_json()).map_err(WireFault::Output)?;
            for row in rows {
                let width = packet_bytes(row.get()).saturating_add(1);
                bytes = bytes.saturating_add(width);
                self.charges.push_back((1, width));
            }
        }
        Ok(bytes)
    }

    fn append_frame(json: &mut Vec<u8>, event: &impl Serialize, body: Option<&Body>) -> Result<usize, WireFault> {
        let start = json.len();
        let extra = if let Some(body) = body {
            body.encode(event, &mut *json)?
        } else {
            serde_json::to_writer(&mut *json, event).map_err(WireFault::Output)?;
            0
        };
        let part = std::str::from_utf8(json.get(start..).unwrap_or_default())
            .map_err(|_| WireFault::Run(Fault::HostFailure))?;
        let width = packet_bytes(part).saturating_add(1).saturating_add(extra);
        Ok(width)
    }
    pub(super) fn attached_frames(
        &mut self,
        events: &[impl Serialize],
        closing: bool,
        body: Option<Box<Body>>,
    ) -> Result<Delivery, WireFault> {
        let prior = self.stored_count;
        let mut bytes = self.restore_widths()?;
        let charges = &mut self.charges;
        let mut consumed = 0;
        let mut reads = Vec::new();
        let mut json = Vec::with_capacity(128);
        json.push(b'[');
        for (i, event) in events.iter().enumerate() {
            if i != 0 {
                json.push(b',');
            }
            let width = Self::append_frame(&mut json, event, body.as_deref())?;
            bytes = bytes.saturating_add(width);
            charges.push_back((1, width));
            while bytes > self.limit.max_bytes || prior + i + 1 - consumed > self.limit.max_events {
                let (count, charge) = charges.pop_front().ok_or(WireFault::Run(Fault::HostFailure))?;
                consumed += count;
                bytes = bytes.saturating_sub(charge);
            }
            if consumed > 0 && reads.is_empty() {
                reads.resize(i, 0);
            }
            if consumed > 0 {
                reads.push(consumed);
            }
        }
        json.push(b']');
        let batch = EncodedEvents(String::from_utf8(json).map_err(|_| WireFault::Run(Fault::HostFailure))?);
        let admission = (consumed > 0).then(|| {
            Box::new(Admission {
                prior,
                reads,
                report: None,
            })
        });
        self.stored_count = prior + events.len() - consumed;
        self.exact_bytes = Some(bytes);
        self.stored_bytes = bytes;
        if closing {
            self.close(true);
        }
        Ok(Delivery {
            typed: Vec::new(),
            inline: None,
            ready: true,
            batch: Some(batch),
            body,
            admission,
        })
    }
}

impl super::RunEvents {
    // For a waiting attached reader only the charge must survive until the
    // next acknowledgement. A constrained frame still needs attached_frames.
    pub(in crate::run_engine) fn reserve_frame(&self, width: usize) -> Result<bool, WireFault> {
        let mut queue = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        if !queue.attached || queue.closed || queue.stored_count != 0 {
            return Ok(false);
        }
        if queue.limit.max_events == 0 || width > queue.limit.max_bytes {
            return Ok(false);
        }
        queue.stored_count = 1;
        queue.stored_bytes = width;
        queue.exact_bytes = Some(width);
        Ok(true)
    }
}

impl Delivery {
    pub(in crate::run_engine) fn then(mut self, next: Self) -> Self {
        self.typed.extend(next.typed);
        Self {
            typed: self.typed,
            inline: next.inline.or(self.inline),
            ready: self.ready || next.ready,
            body: next.body.or(self.body),
            admission: next.admission.or(self.admission),
            batch: EncodedEvents::join(self.batch, next.batch),
        }
    }
}

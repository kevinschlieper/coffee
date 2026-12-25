//! A new request reserves one receipt. A retry can only reuse the
//! original slot if its operation and all 32 fingerprint bytes match.
#![forbid(unsafe_code)]
use super::{RequestLedger, RequestReceipt, Reset, matches_id};

#[repr(i32)]
pub(super) enum Failure {
    Conflict = -1,
    TooOld = -2,
    Session = -3,
}

pub(super) enum Entry<'a> {
    New(&'a mut RequestReceipt),
    Duplicate(&'a mut RequestReceipt),
}

impl RequestLedger {
    pub(super) fn matches(&self, id: &[u8]) -> bool {
        !id.is_empty() && matches_id(&self.session_id, id)
    }

    pub(super) fn find(&mut self, id: u32) -> Option<&mut RequestReceipt> {
        self.receipts
            .iter_mut()
            .find(|r| r.valid && r.request_id == id)
    }

    pub(super) fn begin(
        &mut self,
        session: &[u8],
        operation: u8,
        id: u32,
        fingerprint: &[u8; 32],
    ) -> Result<Entry<'_>, Failure> {
        if id == 0 {
            return Err(Failure::Conflict);
        }
        // Never disclose the watermark or a prior result to another session.
        if !self.matches(session) {
            return Err(Failure::Session);
        }
        if let Some(index) = self
            .receipts
            .iter()
            .position(|r| r.valid && r.request_id == id)
        {
            let prior = self.receipts.get_mut(index).ok_or(Failure::Conflict)?;
            if prior.operation != operation || prior.fingerprint != *fingerprint {
                return Err(Failure::Conflict);
            }
            return Ok(Entry::Duplicate(prior));
        }
        if id <= self.watermark {
            return Err(Failure::TooOld);
        }
        let next = self.next.wrapping_add(1) % (self.receipts.len() as u8);
        let receipt = self
            .receipts
            .get_mut(self.next as usize)
            .ok_or(Failure::Conflict)?;
        receipt.clear();
        receipt.valid = true;
        receipt.operation = operation;
        receipt.state = 1;
        receipt.direction = u8::MAX;
        receipt.request_id = id;
        receipt.fingerprint = *fingerprint;
        self.next = next;
        self.watermark = id;
        Ok(Entry::New(receipt))
    }
}

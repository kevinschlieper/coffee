//! Schema 2 keeps the 1,536-byte record and fixed-order participant rows
//! readable by older workspaces. A short buffer never produces a partial blob.
#![forbid(unsafe_code)]
use super::{BYTES, Record, Stage, TASKS};
use core::mem;

struct Out<'a>(&'a mut [u8]);
impl Out<'_> {
    #[inline(never)]
    fn bytes(&mut self, src: &[u8]) {
        for &ch in src {
            self.byte(ch);
        }
    }

    fn byte(&mut self, ch: u8) {
        if let Some((dst, rest)) = mem::take(&mut self.0).split_first_mut() {
            *dst = ch;
            self.0 = rest;
        }
    }

    #[inline(never)]
    fn number(&mut self, mut n: u32) {
        // Reserve the decimal field in the record itself. Zero needs
        // one digit. A failed reservation leaves no room for the final
        // terminator, so encode() rejects the record.
        let width = n.checked_ilog10().unwrap_or(0) as usize + 1;
        if let Some((digits, rest)) = mem::take(&mut self.0).split_at_mut_checked(width) {
            for byte in digits.iter_mut().rev() {
                *byte = b'0' + (n % 10) as u8;
                n /= 10;
            }
            self.0 = rest;
        }
    }

    #[inline(never)]
    fn quoted(&mut self, src: &[u8]) {
        self.byte(b'"');
        for &ch in src {
            match ch {
                0 => break,
                b'"' | b'\\' => {
                    self.byte(b'\\');
                    self.byte(ch);
                }
                1..=31 => self.byte(b' '),
                _ => self.byte(ch),
            }
        }
        self.byte(b'"');
    }

    #[inline(never)]
    fn field(&mut self, key: &[u8], value: &[u8]) {
        self.bytes(key);
        self.quoted(value);
    }

    #[inline(never)]
    fn count(&mut self, key: &[u8], value: u32) {
        self.bytes(key);
        self.number(value);
    }
}

fn bounded(value: &core::ffi::CStr, max: usize) -> &[u8] {
    let data = value.to_bytes();
    data.get(..max).unwrap_or(data)
}

pub(super) fn error(bytes: &mut [u8; 48], prefix: &[u8], code: i32) {
    let mut out = Out(bytes);
    out.bytes(prefix);
    out.byte(b':');
    if code < 0 {
        out.byte(b'-');
    }
    out.number(code.unsigned_abs());
    out.byte(0);
}

#[inline(never)]
pub(super) fn encode<'a>(
    bytes: &'a mut [u8; BYTES],
    r: &Record,
    stage: Stage<'_>,
) -> Option<&'a [u8]> {
    let mut out = Out(bytes);
    out.count(br#"{"schema_version":2,"sequence":"#, r.sequence);
    out.field(br#","firmware_version":"#, &r.version);
    out.field(br#","release_id":"#, &r.release);
    out.count(br#","reset_reason":"#, r.reset);
    out.count(br#","elapsed_ms":"#, r.elapsed_ms);
    out.count(br#","trial":"#, u32::from(r.trial.is_some()));
    out.count(br#","poc_generation":"#, r.trial.map_or(0, |(n, _)| n));
    out.count(
        br#","poc_slot":"#,
        r.trial.map_or(u32::MAX, |(_, n)| u32::from(n)),
    );
    out.field(br#","payload_path":"#, r.path);
    out.field(br#","stage":"#, bounded(stage.name, 47));
    out.field(br#","task":"#, bounded(stage.task, 23));
    out.field(br#","status":"#, r.status);
    out.field(br#","stage_status":"#, bounded(stage.status, 15));
    out.field(br#","error":"#, &r.error);
    out.field(br#","error_stage":"#, &r.error_stage);
    out.field(br#","error_task":"#, &r.error_task);
    out.count(br#","internal_heap_free_bytes":"#, r.heap[0]);
    out.count(br#","internal_heap_min_free_bytes":"#, r.heap[1]);
    out.count(br#","internal_heap_largest_block_bytes":"#, r.heap[2]);
    out.count(br#","psram_heap_free_bytes":"#, r.heap[3]);
    out.count(br#","task_stack_high_water_bytes":"#, r.stack);
    out.count(br#","startup_min_stack_high_water_bytes":"#, r.minimum);
    out.count(br#","diagnostic_write_failures":"#, r.failures);
    out.field(br#","diagnostic_error":"#, &r.diagnostic);
    out.bytes(br#","participants":["#);
    for (i, (task, p)) in TASKS.iter().zip(&r.participants).enumerate() {
        if i != 0 {
            out.byte(b',');
        }
        out.byte(b'[');
        out.quoted(task);
        out.count(b",", p.sequence);
        if p.sequence == 0 {
            out.bytes(br#","not_started","not_started""#);
        } else {
            out.field(b",", &p.name);
            out.field(b",", &p.status);
        }
        out.count(b",", p.stack);
        out.count(b",", p.minimum);
        out.byte(b']');
    }
    out.bytes(b"]}");
    let used = BYTES - out.0.len();
    *out.0.first_mut()? = 0;
    bytes.get(..used)
}

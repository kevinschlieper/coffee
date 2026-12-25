//! Single startup journal. Workers only publish a static message and a
//! stack sample. Main and storage checkpoints have exclusive writer leases.
#![forbid(unsafe_code)]
use crate::{
    snapshots::copy_text,
    startup_adapter::{self as io, Journal},
};
use core::ffi::CStr;
mod json;

const TASKS: [&[u8]; 6] = [
    b"main",
    b"storage",
    b"telemetry",
    b"touch",
    b"display",
    b"target",
];
const BYTES: usize = 1536;

#[derive(Clone, Copy)]
pub(super) struct Stage<'a> {
    name: &'a CStr,
    task: &'a CStr,
    status: &'a CStr,
    error: Option<&'a CStr>,
    stack: Option<u32>,
}

impl<'a> Stage<'a> {
    fn new(name: &'a CStr, task: &'a CStr, status: &'a CStr, error: Option<&'a CStr>) -> Self {
        Self {
            name,
            task,
            status,
            error,
            stack: None,
        }
    }

    fn main(name: &'a CStr, status: &'a CStr) -> Self {
        Self::new(name, c"main", status, None)
    }
}

struct Participant {
    sequence: u32,
    stack: u32,
    minimum: u32,
    name: [u8; 48],
    status: [u8; 16],
}

impl Participant {
    const EMPTY: Self = Self {
        sequence: 0,
        stack: 0,
        minimum: u32::MAX,
        name: [0; 48],
        status: [0; 16],
    };
}

struct Record {
    sequence: u32,
    reset: u32,
    elapsed_ms: u32,
    trial: Option<(u32, u8)>,
    heap: [u32; 4],
    stack: u32,
    minimum: u32,
    version: [u8; 32],
    release: [u8; 65],
    path: &'static [u8],
    status: &'static [u8],
    error: [u8; 128],
    error_stage: [u8; 48],
    error_task: [u8; 24],
    failures: u32,
    diagnostic: [u8; 48],
    participants: [Participant; TASKS.len()],
}

impl Record {
    const EMPTY: Self = Self {
        sequence: 0,
        reset: 0,
        elapsed_ms: 0,
        trial: None,
        heap: [0; 4],
        stack: 0,
        minimum: u32::MAX,
        version: [0; 32],
        release: [0; 65],
        path: b"unobserved",
        status: b"in_progress",
        error: [0; 128],
        error_stage: [0; 48],
        error_task: [0; 24],
        failures: 0,
        diagnostic: [0; 48],
        participants: [const { Participant::EMPTY }; TASKS.len()],
    };

    fn sample(&mut self, stage: Stage<'_>) {
        io::heap(&mut self.heap);
        self.stack = stage.stack.unwrap_or_else(|| io::stack());
        self.minimum = self.minimum.min(self.stack);
        for (task, participant) in TASKS.iter().zip(&mut self.participants) {
            if *task == stage.task.to_bytes() {
                participant.stack = self.stack;
                participant.minimum = participant.minimum.min(self.stack);
                break;
            }
        }
    }

    fn advance(&mut self, stage: Stage<'_>, status: Option<&'static [u8]>) {
        self.sequence = self.sequence.wrapping_add(1).max(1);
        for (task, participant) in TASKS.iter().zip(&mut self.participants) {
            if *task == stage.task.to_bytes() {
                participant.sequence = self.sequence;
                copy_text(&mut participant.name, stage.name.to_bytes());
                copy_text(&mut participant.status, stage.status.to_bytes());
                break;
            }
        }
        if let Some(value) = status {
            self.status = value;
        }
        if let Some(error) = stage.error.filter(|error| !error.is_empty()) {
            copy_text(&mut self.error, error.to_bytes());
            copy_text(&mut self.error_stage, stage.name.to_bytes());
            copy_text(&mut self.error_task, stage.task.to_bytes());
        }
    }

    fn failed(&mut self, source: &[u8], code: i32) {
        self.failures = self.failures.saturating_add(1);
        json::error(&mut self.diagnostic, source, code);
    }
}

pub(super) struct Writer {
    active: bool,
    started: u64,
    flushed: usize,
    record: Record,
    bytes: [u8; BYTES],
}

impl Writer {
    pub(super) const EMPTY: Self = Self {
        active: false,
        started: 0,
        flushed: 0,
        record: Record::EMPTY,
        bytes: [0; BYTES],
    };

    fn save(
        &mut self,
        journal: &mut Journal,
        stage: Stage<'_>,
        status: Option<&'static [u8]>,
    ) -> bool {
        let rec = &mut self.record;
        rec.elapsed_ms =
            (io::now().saturating_sub(self.started) / 1000).min(u64::from(u32::MAX)) as u32;
        rec.advance(stage, status);
        rec.sample(stage);
        let saved = if let Some(bytes) = json::encode(&mut self.bytes, rec, stage) {
            match journal
                .put(c"current", bytes)
                .and_then(|_| journal.write_sequence(rec.sequence))
                .and_then(|_| journal.commit())
            {
                Ok(()) => {
                    rec.diagnostic[0] = 0;
                    true
                }
                Err(code) => {
                    rec.failed(b"nvs", code);
                    false
                }
            }
        } else {
            false
        };
        rec.sample(stage);
        saved
    }

    fn start(&mut self, name: &CStr, started: u64) -> Option<()> {
        if self.active {
            return Some(());
        }
        let mut journal = Journal::open(c"coffee_startup").ok()?;
        let previous = journal.sequence().ok()?.unwrap_or(0);
        if let Some(bytes) = journal.current(&mut self.bytes).ok()? {
            let confirmed = br#""status":"confirmed""#;
            if !bytes
                .windows(confirmed.len())
                .any(|field| field == confirmed)
            {
                journal.put(c"prior", bytes).ok()?;
            }
        }
        let rec = &mut self.record;
        *rec = Record::EMPTY;
        rec.sequence = previous;
        rec.reset = io::reset();
        copy_text(&mut rec.version, io::version().to_bytes());
        copy_text(&mut rec.release, io::release().to_bytes());
        rec.trial = io::candidate(&rec.release);
        self.started = started;
        self.active = self.save(&mut journal, Stage::main(name, c"enter"), None);
        self.active.then_some(())
    }

    #[inline(never)]
    fn append(&mut self, stage: Stage<'_>, status: Option<&'static [u8]>) {
        match Journal::open(c"coffee_startup") {
            Ok(mut journal) => {
                self.save(&mut journal, stage, status);
            }
            Err(code) => self.record.failed(b"nvs_open", code),
        }
    }

    fn drain(&mut self) {
        while let Some(stage) = io::published(self.flushed) {
            self.append(stage, None);
            self.flushed += 1;
        }
    }

    fn update(&mut self, stage: Stage<'_>, status: Option<&'static [u8]>) {
        if !self.active {
            return;
        }
        if stage.task == c"main" {
            self.drain();
        }
        self.append(stage, status);
    }

    fn compile(&mut self, filename: &CStr, enter: bool) -> bool {
        if !self.active || self.record.trial.is_none() || self.record.release[..64].contains(&0) {
            return false;
        }
        let Some(relative) = filename
            .to_bytes()
            .strip_prefix(b"/flash/releases/")
            .and_then(|path| path.strip_prefix(&self.record.release[..64]))
        else {
            return false;
        };
        let name = match (relative, enter) {
            (b"/controller/boot.py", true) => {
                if self.record.path == b"unobserved" {
                    self.record.path = b"cache_hit";
                    self.update(Stage::main(c"release_install_cache_hit", c"ok"), None);
                }
                c"controller_boot_compile_enter"
            }
            (b"/controller/main.py", true) => c"controller_main_compile_enter",
            (b"/controller/boot.py", false) => c"controller_boot_compile_return",
            (b"/controller/main.py", false) => c"controller_main_compile_return",
            _ => return false,
        };
        self.update(
            Stage::main(name, if enter { c"enter" } else { c"ok" }),
            None,
        );
        true
    }
}

pub(super) fn begin_at(name: &CStr) -> bool {
    let now = io::now();
    io::writer(true, |writer| writer.start(name, now).is_some()).unwrap_or(false)
}

#[inline(never)]
pub(crate) fn begin() -> bool {
    begin_at(c"data_plane_start_entered")
}

#[inline(never)]
pub(crate) fn worker(
    name: &'static CStr,
    task: &'static CStr,
    status: &'static CStr,
    error: Option<&'static CStr>,
) {
    let mut stage = Stage::new(name, task, status, error);
    stage.stack = Some(io::stack());
    io::publish(stage);
}

#[inline(never)]
pub(crate) fn checkpoint(name: &CStr, task: &CStr, status: &CStr, error: Option<&CStr>) {
    io::writer(false, |writer| {
        writer.update(Stage::new(name, task, status, error), None)
    });
}

#[inline(never)]
pub(crate) fn flush() {
    io::writer(false, |writer| {
        if writer.active {
            writer.drain();
        }
    });
}

#[inline(never)]
pub(crate) fn started() {
    io::writer(false, |writer| {
        writer.update(
            Stage::main(c"data_plane_start_returned", c"ok"),
            Some(b"started"),
        )
    });
}

#[inline(never)]
pub(crate) fn fail(name: &CStr, task: &CStr, error: Option<&CStr>) {
    io::writer(false, |writer| {
        writer.update(Stage::new(name, task, c"failed", error), Some(b"failed"))
    });
}

pub(super) fn confirmed() {
    io::writer(false, |writer| {
        writer.update(
            Stage::main(c"application_health_confirmed", c"ok"),
            Some(b"confirmed"),
        );
        writer.active = false;
    });
}

pub(super) fn compile(filename: &CStr, enter: bool) -> bool {
    io::writer(false, |writer| writer.compile(filename, enter)).unwrap_or(false)
}

pub(super) fn cold() {
    io::writer(false, |writer| {
        if writer.active && writer.record.trial.is_some() && writer.record.path == b"unobserved" {
            writer.record.path = b"cold";
            writer.update(Stage::main(c"release_payload_cold_install", c"enter"), None);
        }
    });
}

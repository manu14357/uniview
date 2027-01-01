//! How far something is that is sent or received, as the page shows it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::end::End;
use super::held;

/// The speed is measured over at least this time.
const MEASURED: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    /// For the other computer, or for the answer of its user.
    Waiting,
    /// The user here is asked whether both screens show the same code. Nothing of the files has gone out yet.
    Confirming,
    Running,
    Done,
    Failed,
    Cancelled,
    Refused,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub id: u64,
    /// Of the other computer.
    pub name: String,
    pub is_sending: bool,
    pub state: TransferState,
    /// Empty until both computers know it.
    pub code: String,
    /// The name is one that is known here, but the key is not the one that belongs to it.
    pub is_other_key: bool,
    pub files: u64,
    pub all_files: u64,
    pub bytes: u64,
    pub all_bytes: u64,
    /// In bytes a second.
    pub speed: f64,
    pub ms: f64,
    /// Also of one that is done, when something was left out.
    pub problem: String,
    /// What was received, under its final name.
    pub made: Vec<String>,
}

struct About {
    state: TransferState,
    code: String,
    is_other_key: bool,
    all_files: u64,
    all_bytes: u64,
    began: Option<Instant>,
    took: Duration,
    problem: String,
    made: Vec<String>,
    /// When the speed was last measured, and how many bytes were done then.
    measured: Option<(Instant, u64)>,
    speed: f64,
}

pub struct Transfer {
    pub id: u64,
    pub name: String,
    is_sending: bool,
    is_cancelled: AtomicBool,
    /// Both screens show the same code, says the user here.
    is_confirmed: AtomicBool,
    files: AtomicU64,
    bytes: AtomicU64,
    about: Mutex<About>,
    /// Rings when something is new.
    bell: SyncSender<()>,
    /// Milliseconds that each step takes longer, so that a test can do something in the middle.
    #[cfg(test)]
    pub slow: AtomicU64,
}

impl Transfer {
    pub fn new(id: u64, name: String, is_sending: bool, bell: SyncSender<()>) -> Transfer {
        let about = About {
            state: TransferState::Waiting,
            code: String::new(),
            is_other_key: false,
            all_files: 0,
            all_bytes: 0,
            began: None,
            took: Duration::ZERO,
            problem: String::new(),
            made: Vec::new(),
            measured: None,
            speed: 0.0,
        };
        Transfer {
            id,
            name,
            is_sending,
            is_cancelled: AtomicBool::new(false),
            is_confirmed: AtomicBool::new(false),
            files: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            about: Mutex::new(about),
            bell,
            #[cfg(test)]
            slow: AtomicU64::new(0),
        }
    }

    fn ring(&self) {
        // When it rings already, this is seen with it.
        let _ = self.bell.try_send(());
    }

    pub fn expects(&self, files: u64, bytes: u64) {
        let mut about = held(&self.about);
        (about.all_files, about.all_bytes) = (files, bytes);
        drop(about);
        self.ring();
    }

    pub fn has_code(&self, code: &str) {
        held(&self.about).code = code.to_string();
        self.ring();
    }

    /// The user is asked whether the code is the same on both screens.
    pub fn asks_for_code(&self, is_other_key: bool) {
        let mut about = held(&self.about);
        about.is_other_key = is_other_key;
        if about.state == TransferState::Waiting {
            about.state = TransferState::Confirming;
        }
        drop(about);
        self.ring();
    }

    /// The user says that it is. False if nobody has asked.
    pub fn confirm(&self) -> bool {
        let mut about = held(&self.about);
        if about.state != TransferState::Confirming {
            return false;
        }
        about.state = TransferState::Waiting;
        drop(about);
        self.is_confirmed.store(true, Ordering::Relaxed);
        self.ring();
        true
    }

    pub fn is_confirmed(&self) -> bool {
        self.is_confirmed.load(Ordering::Relaxed)
    }

    /// The files begin to move.
    pub fn begins(&self) {
        let mut about = held(&self.about);
        if about.state == TransferState::Waiting {
            about.state = TransferState::Running;
            about.began = Some(Instant::now());
        }
        drop(about);
        self.ring();
    }

    pub fn moved(&self, files: u64, bytes: u64) {
        self.files.fetch_add(files, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        self.ring();
        #[cfg(test)]
        std::thread::sleep(Duration::from_millis(self.slow.load(Ordering::Relaxed)));
    }

    pub fn is_cancelled(&self) -> bool {
        self.is_cancelled.load(Ordering::Relaxed)
    }

    /// Shown at once. What works on it hears of it a moment later.
    pub fn cancel(&self) {
        self.is_cancelled.store(true, Ordering::Relaxed);
        self.end(TransferState::Cancelled, String::new(), Vec::new());
    }

    pub fn is_ended(&self) -> bool {
        !matches!(held(&self.about).state, TransferState::Waiting | TransferState::Confirming | TransferState::Running)
    }

    /// With what was made, and a word about what was left out; or with what ended it before its time.
    pub fn finish(&self, result: Result<(Vec<String>, String), End>) {
        match result {
            // It can be complete a moment before it hears that it was cancelled. Then the files are there.
            Ok((made, left_out)) => self.end(TransferState::Done, left_out, made),
            Err(_) if self.is_ended() => {}
            Err(end) => {
                let state = match end {
                    End::Cancelled | End::Withdrawn => TransferState::Cancelled,
                    End::Refused => TransferState::Refused,
                    _ => TransferState::Failed,
                };
                self.end(state, end.in_words(&self.name, self.is_sending), Vec::new());
            }
        }
    }

    fn end(&self, state: TransferState, problem: String, made: Vec<String>) {
        let mut about = held(&self.about);
        about.took = about.began.map_or(Duration::ZERO, |began| began.elapsed());
        about.state = state;
        about.problem = problem;
        about.made = made;
        let seconds = about.took.as_secs_f64();
        about.speed = if seconds > 0.0 { self.bytes.load(Ordering::Relaxed) as f64 / seconds } else { 0.0 };
        drop(about);
        self.ring();
    }

    pub fn shown(&self) -> Shown {
        let bytes = self.bytes.load(Ordering::Relaxed);
        let mut about = held(&self.about);
        let is_running = about.state == TransferState::Running;
        if is_running {
            about.measure(bytes);
        }
        let took = about.began.filter(|_| is_running).map_or(about.took, |began| began.elapsed());
        Shown {
            id: self.id,
            name: self.name.clone(),
            is_sending: self.is_sending,
            state: about.state,
            code: about.code.clone(),
            is_other_key: about.is_other_key,
            files: self.files.load(Ordering::Relaxed),
            all_files: about.all_files,
            bytes,
            all_bytes: about.all_bytes,
            speed: about.speed,
            ms: took.as_secs_f64() * 1000.0,
            problem: about.problem.clone(),
            made: about.made.clone(),
        }
    }
}

impl About {
    fn measure(&mut self, bytes: u64) {
        let now = Instant::now();
        let Some((at, before)) = self.measured else {
            self.measured = Some((now, bytes));
            return;
        };
        let passed = now.saturating_duration_since(at);
        if passed < MEASURED {
            return;
        }
        let speed = bytes.saturating_sub(before) as f64 / passed.as_secs_f64();
        // Smoother than it is, so that the numbers can be read.
        self.speed = if self.speed > 0.0 { self.speed * 0.6 + speed * 0.4 } else { speed };
        self.measured = Some((now, bytes));
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::mpsc;

    use super::*;

    pub fn transfer() -> Transfer {
        Transfer::new(1, "Anna".into(), true, mpsc::sync_channel(1).0)
    }

    #[test]
    fn tells_how_far_it_is() {
        let transfer = transfer();
        transfer.expects(3, 300);
        transfer.has_code("012345");
        assert_eq!((transfer.shown().state, transfer.shown().ms), (TransferState::Waiting, 0.0));
        transfer.begins();
        transfer.moved(1, 100);
        let shown = transfer.shown();
        assert_eq!((shown.state, shown.files, shown.all_files, shown.bytes, shown.all_bytes), (TransferState::Running, 1, 3, 100, 300));
        transfer.finish(Err(End::Closed));
        let shown = transfer.shown();
        assert!(shown.state == TransferState::Failed && shown.problem.contains("Anna") && transfer.is_ended());
        let text = serde_json::to_string(&shown).unwrap();
        assert!(text.contains(r#""isSending":true,"state":"failed","code":"012345","isOtherKey":false,"files":1,"allFiles":3"#), "{text}");
    }

    #[test]
    fn is_confirmed_only_when_it_asks() {
        let transfer = transfer();
        assert!(!transfer.confirm() && !transfer.is_confirmed());
        transfer.asks_for_code(true);
        assert!(transfer.shown().state == TransferState::Confirming && transfer.shown().is_other_key && !transfer.is_ended());
        assert!(transfer.confirm() && transfer.is_confirmed() && !transfer.confirm());
        assert_eq!(transfer.shown().state, TransferState::Waiting);
        transfer.cancel();
        transfer.asks_for_code(false);
        assert_eq!(transfer.shown().state, TransferState::Cancelled);
    }

    #[test]
    fn stays_cancelled_unless_it_was_complete() {
        let transfer = transfer();
        transfer.cancel();
        transfer.finish(Err(End::Closed));
        assert!(transfer.shown().state == TransferState::Cancelled && transfer.shown().problem.is_empty());
        // What begins after that stays ended.
        transfer.begins();
        assert!(transfer.is_ended() && transfer.is_cancelled());
        transfer.finish(Ok((vec!["a".into()], String::new())));
        assert_eq!((transfer.shown().state, transfer.shown().made), (TransferState::Done, vec!["a".to_string()]));
    }
}

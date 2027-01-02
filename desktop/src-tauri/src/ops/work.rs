//! A piece of work that goes on beside the window: how far it is, and what it waits for.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{files, held};
use crate::item::Progress;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Copy,
    Move,
    Trash,
    Delete,
    Extract,
    Pack,
    Tidy,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Counting,
    Running,
    Paused,
    Asking,
    Done,
    Failed,
    Cancelled,
}

/// One of two files with the same name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Side {
    pub path: String,
    pub size: u64,
    /// In milliseconds since 1970.
    pub modified: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Question {
    pub from: Side,
    pub to: Side,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Replace,
    Skip,
    Both,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    Pause,
    Resume,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

/// What the page is told.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub kind: JobKind,
    pub state: JobState,
    pub place: String,
    pub current: String,
    pub files: u64,
    pub all_files: u64,
    pub bytes: u64,
    pub all_bytes: u64,
    pub speed: u64,
    pub ms: u64,
    pub question: Option<Question>,
    pub problems: Vec<Problem>,
    pub made: Vec<String>,
    pub skipped: u64,
    /// There is no way back from it.
    pub is_final: bool,
}

/// What work on files tells, and asks.
pub trait Host: Progress {
    /// So many more files and bytes are to be done.
    fn adds(&self, files: u64, bytes: u64);
    /// All is counted.
    fn ends_count(&self);
    /// Returns when all is counted. Until then nothing that is still to be counted may go.
    fn waits_for_count(&self);
    /// These were counted, but will not be done.
    fn leaves_out(&self, files: u64, bytes: u64);
    /// These bytes were told as done, but their file failed.
    fn takes_back(&self, bytes: u64);
    fn skips(&self);
    fn fails(&self, path: &Path, reason: String);
    /// Waits for an answer.
    fn asks(&self, question: Question) -> Choice;
    /// As `goes_on`, but does not wait while it is paused.
    fn is_ended(&self) -> bool;
    /// A folder is about to be moved, renamed or removed, which Windows refuses while it is watched.
    fn lets_go(&self, folder: &Path);
    /// What is done cannot be undone, which the page then does not offer.
    fn has_no_way_back(&self) {}
}

/// The page is told no more often than this.
const TELL: Duration = Duration::from_millis(100);
/// The speed is that of the last two seconds.
const LATE: u64 = 2_000;
/// More problems than these are only counted.
const MOST_PROBLEMS: usize = 1_000;

struct State {
    job: Job,
    is_counted: bool,
    is_paused: bool,
    is_cancelled: bool,
    end: Option<JobState>,
    answer: Option<Choice>,
    /// The answer to all further questions.
    always: Option<Choice>,
    counted: (u64, u64),
    left_out: (u64, u64),
    more_problems: u64,
    started: Instant,
    idle: Duration,
    idle_since: Option<Instant>,
    told: Instant,
    /// Times and bytes of late.
    samples: VecDeque<(u64, u64)>,
}

impl State {
    fn waits(&self) -> bool {
        (self.is_paused || self.job.question.is_some()) && !self.is_cancelled
    }

    /// The time in which nothing is done does not count.
    fn sets_clock(&mut self) {
        match (self.waits(), self.idle_since) {
            (true, None) => self.idle_since = Some(Instant::now()),
            (false, Some(since)) => {
                self.idle += since.elapsed();
                self.idle_since = None;
            }
            _ => {}
        }
    }

    fn ms(&self) -> u64 {
        let now = self.idle_since.unwrap_or_else(Instant::now);
        now.saturating_duration_since(self.started).saturating_sub(self.idle).as_millis() as u64
    }

    fn snapshot(&mut self) -> Job {
        self.told = Instant::now();
        if self.end.is_none() {
            self.job.ms = self.ms();
        }
        let (ms, bytes) = (self.job.ms, self.job.bytes);
        while self.samples.len() > 1 && self.samples.front().is_some_and(|(then, _)| then + LATE < ms) {
            self.samples.pop_front();
        }
        if let Some((then, before)) = self.samples.front().copied() {
            self.job.speed = bytes.saturating_sub(before) * 1000 / ms.saturating_sub(then).max(1);
        }
        self.samples.push_back((ms, bytes));
        // While it is still counted there can be more done than counted.
        self.job.all_files = self.counted.0.saturating_sub(self.left_out.0).max(self.job.files);
        self.job.all_bytes = self.counted.1.saturating_sub(self.left_out.1).max(bytes);
        self.job.state = match self.end {
            Some(end) => end,
            None if self.job.question.is_some() => JobState::Asking,
            None if self.is_paused => JobState::Paused,
            None if !self.is_counted => JobState::Counting,
            None => JobState::Running,
        };
        let mut job = self.job.clone();
        if self.more_problems > 0 {
            job.problems.push(Problem { path: job.place.clone(), reason: format!("{} more files could not be done.", self.more_problems) });
        }
        job
    }
}

type Tell = Box<dyn FnMut(&Job) + Send>;

pub struct Work {
    state: Mutex<State>,
    changed: Condvar,
    /// One question at a time.
    questions: Mutex<()>,
    /// Held while the page is told, so that it hears everything in its order.
    tell: Mutex<Tell>,
    let_go: Box<dyn Fn(&Path) + Send + Sync>,
}

impl Work {
    /// `tell` hears how far it is. It must not call this work again.
    pub fn new(
        id: u64,
        kind: JobKind,
        place: &Path,
        tell: impl FnMut(&Job) + Send + 'static,
        let_go: impl Fn(&Path) + Send + Sync + 'static,
    ) -> Work {
        let job = Job {
            id,
            kind,
            state: JobState::Counting,
            place: files::in_text(place),
            current: String::new(),
            files: 0,
            all_files: 0,
            bytes: 0,
            all_bytes: 0,
            speed: 0,
            ms: 0,
            question: None,
            problems: Vec::new(),
            made: Vec::new(),
            skipped: 0,
            is_final: false,
        };
        let now = Instant::now();
        let state = State {
            job,
            is_counted: false,
            is_paused: false,
            is_cancelled: false,
            end: None,
            answer: None,
            always: None,
            counted: (0, 0),
            left_out: (0, 0),
            more_problems: 0,
            started: now,
            idle: Duration::ZERO,
            idle_since: None,
            told: now,
            samples: VecDeque::from([(0, 0)]),
        };
        Work { state: Mutex::new(state), changed: Condvar::new(), questions: Mutex::new(()), tell: Mutex::new(Box::new(tell)), let_go: Box::new(let_go) }
    }

    pub fn tell(&self) {
        let mut tell = held(&self.tell);
        let job = held(&self.state).snapshot();
        tell(&job);
    }

    /// Changes something, and tells it if the last time was a while ago.
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = held(&self.state);
        change(&mut state);
        let is_due = state.end.is_none() && state.told.elapsed() >= TELL;
        if is_due {
            // So that other threads do not tell the same.
            state.told = Instant::now();
        }
        drop(state);
        if is_due {
            self.tell();
        }
    }

    /// Changes what the work waits for, and tells it at once.
    fn turn(&self, change: impl FnOnce(&mut State)) {
        let mut state = held(&self.state);
        if state.end.is_some() {
            return;
        }
        change(&mut state);
        state.sets_clock();
        drop(state);
        self.changed.notify_all();
        self.tell();
    }

    pub fn control(&self, what: Control) {
        self.turn(|state| match what {
            Control::Pause => state.is_paused = true,
            Control::Resume => state.is_paused = false,
            Control::Cancel => state.is_cancelled = true,
        });
    }

    pub fn answer(&self, choice: Choice, is_for_all: bool) {
        self.turn(|state| {
            if state.job.question.is_none() {
                return;
            }
            match choice {
                Choice::Cancel => state.is_cancelled = true,
                _ if is_for_all => state.always = Some(choice),
                _ => {}
            }
            state.answer = Some(choice);
        });
    }

    /// The last thing that is told.
    pub fn finish(&self, made: &[PathBuf]) {
        {
            let mut state = held(&self.state);
            state.job.ms = state.ms();
            state.is_counted = true;
            state.job.question = None;
            state.job.current.clear();
            state.job.made = made.iter().map(|path| files::in_text(path)).collect();
            let has_nothing = state.job.files == 0 && made.is_empty() && state.job.skipped == 0;
            state.end = Some(match () {
                _ if state.is_cancelled => JobState::Cancelled,
                _ if has_nothing && !state.job.problems.is_empty() => JobState::Failed,
                _ => JobState::Done,
            });
        }
        self.changed.notify_all();
        self.tell();
    }
}

impl Progress for Work {
    fn goes_on(&self) -> bool {
        let mut state = held(&self.state);
        while state.waits() {
            state = self.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        !state.is_cancelled
    }

    fn bytes(&self, count: u64) {
        self.change(|state| state.job.bytes += count);
    }

    fn starts(&self, path: &Path) {
        let current = files::in_text(path);
        self.change(|state| state.job.current = current);
    }

    fn file_done(&self) {
        self.change(|state| state.job.files += 1);
    }
}

impl Host for Work {
    fn adds(&self, files: u64, bytes: u64) {
        self.change(|state| state.counted = (state.counted.0 + files, state.counted.1 + bytes));
    }

    fn ends_count(&self) {
        self.turn(|state| state.is_counted = true);
    }

    fn waits_for_count(&self) {
        let mut state = held(&self.state);
        while !state.is_counted && !state.is_cancelled {
            state = self.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn leaves_out(&self, files: u64, bytes: u64) {
        self.change(|state| state.left_out = (state.left_out.0 + files, state.left_out.1 + bytes));
    }

    fn takes_back(&self, bytes: u64) {
        self.change(|state| state.job.bytes = state.job.bytes.saturating_sub(bytes));
    }

    fn skips(&self) {
        self.change(|state| state.job.skipped += 1);
    }

    fn fails(&self, path: &Path, reason: String) {
        let problem = Problem { path: files::in_text(path), reason };
        self.change(|state| {
            if state.job.problems.len() < MOST_PROBLEMS {
                state.job.problems.push(problem);
            } else {
                state.more_problems += 1;
            }
        });
    }

    fn asks(&self, question: Question) -> Choice {
        let _one = held(&self.questions);
        {
            let state = held(&self.state);
            if state.is_cancelled {
                return Choice::Cancel;
            }
            if let Some(always) = state.always {
                return always;
            }
        }
        self.turn(|state| {
            state.answer = None;
            state.job.question = Some(question);
        });
        let choice = {
            let mut state = held(&self.state);
            loop {
                if state.is_cancelled {
                    break Choice::Cancel;
                }
                if let Some(choice) = state.answer.take() {
                    break choice;
                }
                state = self.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        self.turn(|state| state.job.question = None);
        choice
    }

    fn is_ended(&self) -> bool {
        held(&self.state).is_cancelled
    }

    fn lets_go(&self, folder: &Path) {
        (self.let_go)(&files::shown(folder));
    }

    fn has_no_way_back(&self) {
        held(&self.state).job.is_final = true;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{mpsc, Arc};

    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    fn work() -> (Arc<Work>, mpsc::Receiver<Job>) {
        let (send, told) = mpsc::channel();
        let tell = move |job: &Job| drop(send.send(job.clone()));
        (Arc::new(Work::new(7, JobKind::Copy, Path::new("place"), tell, |_| {})), told)
    }

    fn until(told: &mpsc::Receiver<Job>, state: JobState) -> Job {
        loop {
            let job = told.recv_timeout(LONG).expect("nothing is told any more");
            if job.state == state {
                return job;
            }
        }
    }

    fn question() -> Question {
        let side = |path: &str| Side { path: path.into(), size: 1, modified: 2 };
        Question { from: side("a"), to: side("b") }
    }

    #[test]
    fn counts_and_ends() {
        let (work, told) = work();
        work.adds(3, 30);
        work.leaves_out(1, 10);
        work.ends_count();
        work.bytes(20);
        work.takes_back(5);
        work.file_done();
        work.finish(&["made".into()]);
        let job = until(&told, JobState::Done);
        assert_eq!((job.files, job.all_files, job.bytes, job.all_bytes), (1, 2, 15, 20));
        assert_eq!((job.id, job.made), (7, vec!["made".to_string()]));
    }

    #[test]
    fn fails_only_when_nothing_was_done() {
        let (first, told) = work();
        first.fails(Path::new("a"), "why".into());
        first.finish(&[]);
        assert_eq!(until(&told, JobState::Failed).problems.len(), 1);
        let (second, told) = work();
        second.fails(Path::new("a"), "why".into());
        second.file_done();
        second.finish(&[]);
        until(&told, JobState::Done);
    }

    #[test]
    fn waits_while_it_is_paused() {
        let started = Instant::now();
        let (work, told) = work();
        work.ends_count();
        work.control(Control::Pause);
        until(&told, JobState::Paused);
        let paused = Instant::now();
        let (send, went_on) = mpsc::channel();
        let other = work.clone();
        std::thread::spawn(move || send.send(other.goes_on()));
        assert!(went_on.recv_timeout(Duration::from_millis(150)).is_err());
        let pause = paused.elapsed();
        work.control(Control::Resume);
        assert!(went_on.recv_timeout(LONG).unwrap());
        work.finish(&[]);
        // However slow this computer is: all the time but that of the pause.
        let ms = until(&told, JobState::Done).ms;
        assert!(u128::from(ms) <= (started.elapsed() - pause).as_millis() + 1, "the pause counted");
    }

    #[test]
    fn asks_and_remembers_the_answer_for_all() {
        let (work, told) = work();
        work.ends_count();
        let other = work.clone();
        let asked = std::thread::spawn(move || [other.asks(question()), other.asks(question()), other.asks(question())]);
        assert_eq!(until(&told, JobState::Asking).question, Some(question()));
        work.answer(Choice::Replace, false);
        until(&told, JobState::Running);
        until(&told, JobState::Asking);
        work.answer(Choice::Skip, true);
        assert_eq!(asked.join().unwrap(), [Choice::Replace, Choice::Skip, Choice::Skip]);
        assert!(work.goes_on());
    }

    #[test]
    fn ends_when_a_question_is_cancelled() {
        let (work, told) = work();
        let other = work.clone();
        let asked = std::thread::spawn(move || other.asks(question()));
        until(&told, JobState::Asking);
        work.answer(Choice::Cancel, false);
        assert_eq!(asked.join().unwrap(), Choice::Cancel);
        assert!(!work.goes_on() && work.is_ended());
        work.finish(&[]);
        until(&told, JobState::Cancelled);
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let (work, told) = work();
        work.finish(&[]);
        let text = serde_json::to_value(until(&told, JobState::Done)).unwrap();
        for key in ["id", "kind", "state", "place", "current", "files", "allFiles", "bytes", "allBytes", "speed", "ms", "question", "problems", "made", "skipped"] {
            assert!(text.get(key).is_some(), "{key}");
        }
        assert_eq!((text["kind"].as_str(), text["state"].as_str()), (Some("copy"), Some("done")));
    }
}

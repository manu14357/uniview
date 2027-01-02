//! Two computers in one: both ends are here, and nothing leaves 127.0.0.1.

use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::engine::{Ask, Engine, Reach};
use super::find::{Announcement, Word};
use super::secure::{self, YES};
use super::{kept, list};
use super::list::First;
use super::transfer::{Shown, TransferState};

pub struct Computer {
    pub engine: Arc<Engine>,
    folder: TempDir,
    reach: Reach,
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.engine.close();
    }
}

impl Computer {
    pub fn new(name: &str) -> Computer {
        Computer::with(name, Reach::SELF)
    }

    pub fn with(name: &str, reach: Reach) -> Computer {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new(folder.path().join("settings"), folder.path().join("received"), reach, |_| ());
        engine.set(true, name).unwrap();
        Computer { engine, folder, reach }
    }

    /// As if the app was closed and opened again.
    pub fn starts_again(&mut self) {
        self.engine.close();
        wait_for(|| self.engine.state().transfers.iter().all(|shown| !is_going(shown)).then_some(()));
        self.engine = Engine::new(self.at("settings"), self.at("received"), self.reach, |_| ());
        self.engine.resume();
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    pub fn write(&self, path: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn says(&self, word: Word, port: u16) -> Announcement {
        let keys = kept::keys(&self.at("settings")).unwrap();
        let name = self.engine.state().name;
        let mut id = [0; 8];
        id.copy_from_slice(&keys.public[..8]);
        Announcement { word, id, key: keys.public, port, name }
    }

    /// Hears of the other one, and sends it something. At the first contact it says that the codes are the same.
    pub fn sends(&self, to: &Computer, paths: &[PathBuf]) -> u64 {
        self.sends_by(to.engine.port().unwrap(), to, paths)
    }

    pub fn sends_by(&self, port: u16, to: &Computer, paths: &[PathBuf]) -> u64 {
        let id = self.calls(port, to, paths);
        if !self.engine.state().others[0].is_known {
            self.is_asked_for_code(id);
            self.engine.confirm(id, true).unwrap();
        }
        id
    }

    pub fn is_asked_for_code(&self, id: u64) -> Shown {
        wait_for(|| self.shown(id).filter(|shown| shown.state == TransferState::Confirming))
    }

    pub fn calls(&self, port: u16, to: &Computer, paths: &[PathBuf]) -> u64 {
        self.engine.meets(to.says(Word::Here, port), IpAddr::V4(Ipv4Addr::LOCALHOST));
        let other = self.engine.state().others[0].id.clone();
        self.engine.send(&other, paths.to_vec()).unwrap()
    }

    /// The whole question, with what is to come.
    pub fn asked(&self) -> Ask {
        wait_for(|| self.engine.state().asks.into_iter().find(|ask| ask.is_ready))
    }

    /// The short one before it, with the code.
    pub fn is_shown_the_code(&self) -> Ask {
        wait_for(|| self.engine.state().asks.into_iter().find(|ask| !ask.is_ready))
    }

    pub fn shown(&self, id: u64) -> Option<Shown> {
        self.engine.state().transfers.into_iter().find(|transfer| transfer.id == id)
    }

    /// How it has ended. A slow computer may take its time, as long as something happens.
    pub fn ended(&self, id: u64) -> Shown {
        let (start, mut last) = (Instant::now(), None);
        let mut since = start;
        loop {
            let shown = self.shown(id);
            let now = shown.as_ref().map(|shown| (shown.state, shown.files, shown.bytes, shown.here));
            if let Some(shown) = shown.filter(|shown| !is_going(shown)) {
                return shown;
            }
            if now != last {
                (last, since) = (now, Instant::now());
            }
            assert!(since.elapsed() < Duration::from_secs(30), "nothing happens any more: {last:?}");
            assert!(start.elapsed() < Duration::from_secs(240), "it took too long: {last:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn received(&self) -> Vec<String> {
        let folder = self.at("received");
        let mut all = Vec::new();
        tree(&folder, &folder, &mut all);
        all.sort_unstable();
        all
    }
}

pub fn is_going(shown: &Shown) -> bool {
    use TransferState::*;
    matches!(shown.state, Waiting | Confirming | Running | Broken)
}

pub fn wait_for<T>(mut look: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < until, "it took too long");
        thread::sleep(Duration::from_millis(10));
    }
}

/// All that is in a folder: folders with `/` at the end, files with their content or its length.
pub fn tree(top: &Path, folder: &Path, all: &mut Vec<String>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = path.strip_prefix(top).unwrap().to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            all.push(format!("{name}/"));
            tree(top, &path, all);
        } else {
            // What is not complete can go in this moment.
            let content = fs::read(&path).unwrap_or_default();
            let text = if content.len() < 20 { String::from_utf8_lossy(&content).into_owned() } else { content.len().to_string() };
            all.push(format!("{name}={text}"));
        }
    }
}

pub fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut out = Vec::with_capacity(length + 8);
    while out.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(length);
    out
}

#[test]
fn a_folder_arrives_whole() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let large = noise((3 << 20) + 12_345);
    anna.write("things/large.bin", &large);
    anna.write("things/deep/er/a.txt", "a");
    anna.write("things/empty.txt", "");
    fs::create_dir_all(anna.at("things/nothing in it")).unwrap();
    for number in 0..150 {
        anna.write(&format!("things/many/{number}.txt"), format!("number {number}"));
    }
    let single = anna.write("single.txt", "single");
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::OpenOptions::new().write(true).open(&single).unwrap().set_modified(time).unwrap();

    let id = anna.sends(&ben, &[anna.at("things"), single]);
    let ask = ben.asked();
    assert_eq!((ask.name.as_str(), ask.files), ("Anna", 154));
    assert_eq!(ask.names, ["things", "single.txt"]);
    assert!(ben.received().is_empty(), "nothing before it is accepted");
    let waiting = wait_for(|| anna.shown(id).filter(|shown| !shown.code.is_empty()));
    assert_eq!((waiting.code, waiting.state), (ask.code.clone(), TransferState::Waiting));
    ben.engine.answer(ask.id, true, false).unwrap();

    let sent = anna.ended(id);
    let got = ben.ended(ask.id);
    assert_eq!((sent.state, sent.problem.as_str()), (TransferState::Done, ""));
    assert_eq!((got.state, got.problem.as_str()), (TransferState::Done, ""));
    for shown in [&sent, &got] {
        assert_eq!((shown.files, shown.bytes), (shown.all_files, shown.all_bytes));
    }
    assert_eq!(got.made.len(), 2);
    assert!(got.made.iter().all(|path| Path::new(path).exists()));

    let received = ben.received();
    assert_eq!(received.len(), 154 + 5);
    for one in ["things/deep/er/a.txt=a", "things/empty.txt=", "things/nothing in it/", "things/many/149.txt=number 149", "single.txt=single"] {
        assert!(received.iter().any(|name| name == one), "{one}");
    }
    assert!(fs::read(ben.at("received/things/large.bin")).unwrap() == large);
    assert_eq!(fs::metadata(ben.at("received/single.txt")).unwrap().modified().unwrap(), time);
    // A transfer that has ended can be put away.
    anna.engine.forget_transfer(id);
    assert!(anna.shown(id).is_none());
}

#[test]
fn nothing_takes_the_place_of_what_is_there() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    ben.write("received/a.txt", "old");
    ben.write("received/b/c.txt", "old");
    let paths = [anna.write("a.txt", "new"), anna.write("b/c.txt", "new").parent().unwrap().to_path_buf(), anna.write("other/A.txt", "also")];
    anna.sends(&ben, &paths);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, false).unwrap();
    assert_eq!(ben.ended(ask.id).state, TransferState::Done);
    let received = ben.received();
    for one in ["a.txt=old", "b/c.txt=old", "b (2)/c.txt=new"] {
        assert!(received.iter().any(|name| name == one), "{one}: {received:?}");
    }
    // To Windows and macOS `a.txt` and `A.txt` are one name: both came, and under new ones.
    for end in [".txt=new", ".txt=also"] {
        assert!(received.iter().any(|name| name.to_lowercase().starts_with("a (") && name.ends_with(end)), "{end}: {received:?}");
    }
}

#[test]
fn what_is_refused_leaves_nothing() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let id = anna.sends(&ben, &[anna.write("a.txt", "a")]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, false, true).unwrap();
    let ended = anna.ended(id);
    assert_eq!(ended.state, TransferState::Refused);
    assert!(ended.problem.contains("Ben"));
    let state = ben.engine.state();
    assert!(state.asks.is_empty() && state.transfers.is_empty() && state.trusted.is_empty());
    assert!(ben.received().is_empty());
    assert!(ben.engine.answer(ask.id, true, false).is_err(), "it was answered already");
}

#[test]
fn a_request_goes_when_its_sender_cancels() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let id = anna.sends(&ben, &[anna.write("a.txt", "a")]);
    let ask = ben.asked();
    anna.engine.cancel(id);
    assert_eq!(anna.shown(id).unwrap().state, TransferState::Cancelled);
    wait_for(|| ben.engine.state().asks.is_empty().then_some(()));
    assert!(ben.engine.answer(ask.id, true, false).is_err());
    assert!(ben.received().is_empty());
}

/// Cancels in the middle, at one of the two ends. Slow enough that it is not done before.
fn cancels(is_sender: bool) {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    for computer in [&anna, &ben] {
        computer.engine.slow.store(40, Ordering::Relaxed);
    }
    anna.write("things/first.txt", "first");
    let path = anna.at("things/large.bin");
    fs::File::create(&path).unwrap().set_len(160 << 20).unwrap();
    let id = anna.sends(&ben, &[anna.at("things")]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, false).unwrap();
    wait_for(|| ben.shown(ask.id).filter(|shown| shown.bytes > 1 << 20));
    if is_sender {
        anna.engine.cancel(id);
    } else {
        ben.engine.cancel(ask.id);
    }
    assert_eq!(anna.ended(id).state, TransferState::Cancelled);
    let ended = ben.ended(ask.id);
    assert!(ended.state == TransferState::Cancelled && ended.bytes < ended.all_bytes);
    wait_for(|| ben.received().is_empty().then_some(()));
    assert!(path.exists());
}

#[test]
fn the_sender_cancels_and_nothing_half_stays() {
    cancels(true);
}

#[test]
fn the_receiver_cancels_and_nothing_half_stays() {
    cancels(false);
}

#[test]
fn a_trusted_computer_is_not_asked_for_again() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    anna.sends(&ben, &[anna.write("a.txt", "a")]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, true).unwrap();
    ben.ended(ask.id);
    let trusted = ben.engine.state().trusted;
    assert_eq!((trusted.len(), trusted[0].name.as_str()), (1, "Anna"));

    let id = anna.sends(&ben, &[anna.at("a.txt")]);
    assert_eq!(anna.ended(id).state, TransferState::Done);
    wait_for(|| (ben.received() == ["a (2).txt=a", "a.txt=a"]).then_some(()));

    // Somebody else with the same name is asked for.
    let other = Computer::new("Anna");
    let id = other.sends(&ben, &[other.write("b.txt", "b")]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, false, false).unwrap();
    assert_eq!(other.ended(id).state, TransferState::Refused);

    ben.engine.forget_trusted(&trusted[0].key).unwrap();
    assert!(ben.engine.state().trusted.is_empty());
    let id = anna.sends(&ben, &[anna.at("a.txt")]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, false, false).unwrap();
    assert_eq!(anna.ended(id).state, TransferState::Refused);
}

/// Hands on all that comes to `port`. Of what the caller says, one bit is another one after so many bytes, or it hangs up there.
fn between(port: u16, after: usize, changes: bool) -> u16 {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let own = door.local_addr().unwrap().port();
    thread::spawn(move || {
        let (caller, _) = door.accept().unwrap();
        let called = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (mut back_in, mut back_out) = (called.try_clone().unwrap(), caller.try_clone().unwrap());
        thread::spawn(move || {
            let _ = std::io::copy(&mut back_in, &mut back_out);
            let _ = back_out.shutdown(Shutdown::Write);
        });
        let (mut from, mut to) = (caller, called);
        let (mut buffer, mut passed) = (vec![0; 10_000], 0);
        while let Ok(count) = from.read(&mut buffer) {
            if count == 0 {
                break;
            }
            if (passed..passed + count).contains(&after) {
                if !changes {
                    let _ = to.shutdown(Shutdown::Both);
                    let _ = from.shutdown(Shutdown::Both);
                    return;
                }
                buffer[after - passed] ^= 1;
            }
            passed += count;
            if to.write_all(&buffer[..count]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Write);
    });
    own
}

#[test]
fn bytes_that_were_changed_are_not_kept() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let path = anna.write("a.bin", noise(3 << 20));
    let port = between(ben.engine.port().unwrap(), 1_500_000, true);
    let id = anna.sends_by(port, &ben, &[path]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, false).unwrap();
    let got = ben.ended(ask.id);
    assert!(got.state == TransferState::Failed && !got.problem.is_empty() && got.made.is_empty());
    assert_eq!(anna.ended(id).state, TransferState::Failed);
    assert!(ben.received().is_empty());
}

#[test]
fn a_broken_connection_to_an_old_version_is_told_and_leaves_nothing() {
    for (one, other) in [(1, 2), (2, 1)] {
        breaks_with_an_old_one(one, other);
    }
}

fn breaks_with_an_old_one(one: u8, other: u8) {
    let speaks = |version: u8| Reach { version, ..Reach::SELF };
    let (anna, ben) = (Computer::with("Anna", speaks(one)), Computer::with("Ben", speaks(other)));
    let path = anna.write("a.bin", noise(3 << 20));
    let port = between(ben.engine.port().unwrap(), 1_500_000, false);
    let id = anna.sends_by(port, &ben, &[path]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, false).unwrap();
    for (computer, id) in [(&ben, ask.id), (&anna, id)] {
        let ended = computer.ended(id);
        assert!(ended.state == TransferState::Failed && ended.problem.contains("connection"), "{}", ended.problem);
    }
    assert!(ben.received().is_empty());
}

#[test]
fn another_computer_at_the_same_address_gets_nothing() {
    let (anna, ben, eve) = (Computer::new("Anna"), Computer::new("Ben"), Computer::new("Ben"));
    let id = anna.calls(eve.engine.port().unwrap(), &ben, &[anna.write("a.txt", "a")]);
    let ended = anna.ended(id);
    assert!(ended.state == TransferState::Failed && ended.problem.contains("Another computer"), "{}", ended.problem);
    assert!(ended.code.is_empty());
    assert!(eve.received().is_empty() && eve.engine.state().asks.is_empty() && ben.engine.state().asks.is_empty());
}

#[test]
fn nothing_goes_out_before_the_codes_are_compared() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let secret = anna.write("secret plan.txt", "secret");
    let port = ben.engine.port().unwrap();
    let id = anna.calls(port, &ben, std::slice::from_ref(&secret));
    let confirming = anna.is_asked_for_code(id);
    let short = ben.is_shown_the_code();
    assert_eq!((confirming.code, short.name.as_str()), (short.code.clone(), "Anna"));
    assert!(!confirming.is_other_key);
    // Neither names nor numbers, and it cannot be accepted yet.
    assert!(short.names.is_empty() && short.files == 0 && short.bytes == 0);
    assert!(ben.engine.answer(short.id, true, true).is_err());
    thread::sleep(Duration::from_millis(200));
    assert!(ben.engine.state().asks.iter().all(|ask| !ask.is_ready));

    anna.engine.confirm(id, true).unwrap();
    let full = ben.asked();
    assert_eq!((full.id, full.code, full.files), (short.id, short.code, 1));
    assert_eq!(full.names, ["secret plan.txt"]);
    assert!(anna.engine.confirm(id, true).is_err(), "it was confirmed already");
    ben.engine.answer(full.id, true, false).unwrap();
    assert_eq!(anna.ended(id).state, TransferState::Done);

    // From now on one click is enough, also after a new start.
    assert!(anna.engine.state().others[0].is_known);
    let known = kept::load(&anna.at("settings")).known;
    assert_eq!((known.len(), known[0].name.as_str()), (1, "Ben"));
    let id = anna.calls(port, &ben, std::slice::from_ref(&secret));
    let full = ben.asked();
    ben.engine.answer(full.id, false, false).unwrap();
    assert_eq!(anna.ended(id).state, TransferState::Refused);

    anna.engine.forget_trusted(&known[0].key).unwrap();
    let id = anna.calls(port, &ben, &[secret]);
    anna.is_asked_for_code(id);
    anna.engine.confirm(id, false).unwrap();
    assert_eq!(anna.shown(id).unwrap().state, TransferState::Cancelled);
    wait_for(|| ben.engine.state().asks.is_empty().then_some(()));
    assert!(!anna.engine.state().others[0].is_known);
}

#[test]
fn the_receiver_can_refuse_before_it_knows_what_comes() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let id = anna.calls(ben.engine.port().unwrap(), &ben, &[anna.write("a.txt", "a")]);
    anna.is_asked_for_code(id);
    ben.engine.answer(ben.is_shown_the_code().id, false, false).unwrap();
    assert_eq!(anna.ended(id).state, TransferState::Refused);
    assert!(anna.engine.confirm(id, true).is_err() && anna.engine.state().known.is_empty());
    assert!(ben.received().is_empty());
}

#[test]
fn a_trusted_sender_still_compares_the_codes_first() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let id = anna.sends(&ben, &[anna.write("a.txt", "a")]);
    ben.engine.answer(ben.asked().id, true, true).unwrap();
    anna.ended(id);
    anna.engine.forget_trusted(&anna.engine.state().known[0].key).unwrap();
    let id = anna.calls(ben.engine.port().unwrap(), &ben, &[anna.at("a.txt")]);
    assert_eq!(anna.is_asked_for_code(id).code, ben.is_shown_the_code().code);
    anna.engine.confirm(id, true).unwrap();
    // Nobody has to accept it there.
    assert_eq!(anna.ended(id).state, TransferState::Done);
    wait_for(|| ben.engine.state().asks.is_empty().then_some(()));
}

#[test]
fn an_impostor_with_a_known_name_gets_nothing() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let secret = anna.write("secret plan.txt", "secret");
    let id = anna.sends(&ben, std::slice::from_ref(&secret));
    ben.engine.answer(ben.asked().id, true, false).unwrap();
    assert_eq!(anna.ended(id).state, TransferState::Done);

    // The same name with another key. It accepts at once, without waiting for anything.
    let eve = Computer::new(" ben ");
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let keys = kept::keys(&eve.at("settings")).unwrap();
    let impostor = thread::spawn(move || {
        let soon = Instant::now() + Duration::from_secs(20);
        let mut link = secure::answer(door.accept().unwrap().0, &keys, secure::VERSION, soon).unwrap();
        let heard = list::meet(&mut link.ears, link.version).unwrap();
        link.mouth.say(YES, &[]).unwrap();
        let mut more = Vec::new();
        while let Ok((kind, what)) = link.ears.hear() {
            more.push((kind, what));
        }
        (heard, more)
    });
    anna.engine.meets(ben.says(Word::Bye, 1), IpAddr::V4(Ipv4Addr::LOCALHOST));
    let id = anna.calls(port, &eve, std::slice::from_ref(&secret));
    assert_eq!(anna.ended(id).state, TransferState::Failed);
    let (heard, more) = impostor.join().unwrap();
    assert_eq!(heard, First::New { name: "Anna".to_string(), is_known: false });
    assert!(more.iter().all(|(kind, _)| *kind != secure::BYTES), "{more:?}");

    // One that is patient is told apart by its key, and gets nothing either.
    let id = anna.calls(eve.engine.port().unwrap(), &eve, &[secret]);
    assert!(anna.is_asked_for_code(id).is_other_key);
    let short = eve.is_shown_the_code();
    assert!(short.names.is_empty() && short.files == 0);
    anna.engine.confirm(id, false).unwrap();
    wait_for(|| eve.engine.state().asks.is_empty().then_some(()));
    assert!(eve.received().is_empty() && anna.engine.state().known.len() == 1);
}

/// How fast a large file goes from one end to the other: `cargo test nearby::tests::speed -- --ignored --nocapture`
#[test]
#[ignore = "takes 1 GB for a moment"]
fn speed() {
    const SIZE: usize = 400 << 20;
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let path = anna.write("large.bin", noise(SIZE));
    anna.sends(&ben, &[path]);
    let ask = ben.asked();
    ben.engine.answer(ask.id, true, false).unwrap();
    let until = Instant::now() + Duration::from_secs(300);
    while ben.shown(ask.id).is_none_or(|shown| shown.state == TransferState::Running) && Instant::now() < until {
        thread::sleep(Duration::from_millis(50));
    }
    let got = ben.ended(ask.id);
    assert_eq!(got.state, TransferState::Done);
    println!("{} MB in {:.0} ms: {:.0} MB/s", SIZE >> 20, got.ms, SIZE as f64 / 1000.0 / got.ms);
}

#[test]
fn nothing_is_open_while_it_is_off() {
    let ben = Computer::new("Ben");
    let port = ben.engine.port().unwrap();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    let anna = Computer::new("Anna");
    ben.engine.meets(anna.says(Word::Here, 1), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(ben.engine.state().others.len(), 1);
    ben.engine.set(false, "Ben").unwrap();
    assert!(TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3)).is_err());
    let state = ben.engine.state();
    assert!(!state.is_on && state.others.is_empty() && ben.engine.port().is_none());
    assert!(ben.engine.send("00", vec![ben.at("a")]).is_err());
    // It stays as it was for the next start.
    assert!(!kept::load(&ben.at("settings")).is_on);
    ben.engine.resume();
    assert!(ben.engine.port().is_none());
}

#[test]
fn knows_the_others_by_their_key() {
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    let near = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let said = ben.says(Word::Here, 5);
    let names = || anna.engine.state().others.into_iter().map(|other| other.name).collect::<Vec<_>>();
    anna.engine.meets(said.clone(), near);
    // Somebody else cannot change its name or send it away.
    anna.engine.meets(Announcement { key: [1; 32], name: "Eve".into(), ..said.clone() }, near);
    anna.engine.meets(Announcement { key: [1; 32], word: Word::Bye, ..said.clone() }, near);
    assert_eq!(names(), ["Ben"]);
    anna.engine.meets(Announcement { name: "Ben’s laptop".into(), ..said.clone() }, near);
    assert_eq!(names(), ["Ben’s laptop"]);
    // After a new start it has another number, and is still one computer.
    anna.engine.meets(Announcement { id: [3; 8], ..said.clone() }, near);
    assert_eq!(names(), ["Ben"]);
    anna.engine.meets(Announcement { id: [3; 8], word: Word::Bye, ..said }, near);
    assert!(names().is_empty());
    // It does not meet itself.
    anna.engine.meets(anna.says(Word::Here, 5), near);
    assert!(names().is_empty());
}

#[test]
fn settings_are_kept_and_checked() {
    let ben = Computer::new("  Ben\n");
    assert_eq!(ben.engine.state().name, "Ben");
    assert!(ben.engine.set_folder("not/absolute".into()).is_err() && ben.engine.set_folder(ben.at("gone")).is_err());
    fs::create_dir(ben.at("other")).unwrap();
    ben.engine.set_folder(ben.at("other")).unwrap();
    assert_eq!(ben.engine.state().folder, ben.at("other"));
    let kept = kept::load(&ben.at("settings"));
    assert!(kept.is_on && kept.name == "Ben" && kept.folder == Some(ben.at("other")));
    ben.engine.set(true, "").unwrap();
    assert_eq!(ben.engine.state().name, kept::computer_name());
    let text = serde_json::to_string(&ben.engine.state()).unwrap();
    assert!(text.starts_with(r#"{"isOn":true,"name":"#) && text.contains(r#""trusted":[],"known":[],"others":[],"asks":[],"transfers":[],"problem":"""#), "{text}");
}

//! Connections that break: at chosen places and at random ones. Nothing leaves 127.0.0.1.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::engine::Reach;
use super::find::Word;
use super::journal::{Journal, Note};
use super::secure::{self, Keys, Secret, NO};
use super::tests::{noise, wait_for, Computer};
use super::transfer::{Shown, TransferState};
use super::{kept, list};

/// How a connection ends.
#[derive(Clone, Copy, Debug)]
enum Cut {
    /// Both ends see it after so many bytes.
    Both(usize),
    /// Only the one who called sees it. To the other one it is silent.
    Silent(usize),
}

#[derive(Default)]
struct Cable {
    /// For the connections that follow, one after the other.
    cuts: Mutex<VecDeque<Cut>>,
    /// From when on they count. The list of files has to have been accepted first.
    is_armed: AtomicBool,
    /// Nobody gets through.
    is_out: AtomicBool,
    /// It goes out with the next cut.
    goes_out: AtomicBool,
    breaks: AtomicUsize,
    /// The silent ones stay open.
    open: Mutex<Vec<TcpStream>>,
}

/// Hands on all that comes to a port, until it is cut.
struct Wire {
    port: u16,
    cable: Arc<Cable>,
}

impl Wire {
    fn to(port: u16, cuts: &[Cut]) -> Wire {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let wire = Wire { port: door.local_addr().unwrap().port(), cable: Arc::default() };
        wire.cable.cuts.lock().unwrap().extend(cuts);
        let cable = wire.cable.clone();
        thread::spawn(move || {
            for caller in door.incoming().flatten() {
                if cable.is_out.load(Ordering::SeqCst) {
                    continue;
                }
                let Ok(called) = TcpStream::connect(("127.0.0.1", port)) else { continue };
                let now: Arc<Mutex<Option<Cut>>> = Arc::default();
                for (from, to) in [(&caller, &called), (&called, &caller)] {
                    let (from, to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                    let (ends, cable, now) = ((caller.try_clone().unwrap(), called.try_clone().unwrap()), cable.clone(), now.clone());
                    thread::spawn(move || hand_on(from, to, &ends, &cable, &now));
                }
            }
        });
        wire
    }

    fn arm(&self) {
        self.cable.is_armed.store(true, Ordering::SeqCst);
    }

    fn goes_out_with_the_cut(&self) {
        self.cable.goes_out.store(true, Ordering::SeqCst);
    }

    fn is_good_again(&self) {
        self.cable.is_out.store(false, Ordering::SeqCst);
    }

    fn breaks(&self) -> usize {
        self.cable.breaks.load(Ordering::SeqCst)
    }
}

fn hand_on(mut from: TcpStream, mut to: TcpStream, (caller, called): &(TcpStream, TcpStream), cable: &Cable, now: &Mutex<Option<Cut>>) {
    let mut buffer = vec![0; 10_000];
    while let Ok(count) = from.read(&mut buffer) {
        if count == 0 {
            break;
        }
        let mut cut = now.lock().unwrap();
        if cut.is_none() && cable.is_armed.load(Ordering::SeqCst) {
            *cut = cable.cuts.lock().unwrap().pop_front();
        }
        let (mut passes, mut is_cut) = (count, false);
        // The other way was cut, and that counts once for both.
        if matches!(*cut, Some(Cut::Silent(0))) {
            return;
        }
        if let Some(Cut::Both(left) | Cut::Silent(left)) = cut.as_mut() {
            passes = count.min(*left);
            is_cut = *left <= count;
            *left -= passes;
        }
        let is_written = to.write_all(&buffer[..passes]).is_ok();
        if is_cut {
            cable.is_out.fetch_or(cable.goes_out.load(Ordering::SeqCst), Ordering::SeqCst);
            if matches!(*cut, Some(Cut::Silent(_))) {
                cable.open.lock().unwrap().push(called.try_clone().unwrap());
            } else {
                let _ = called.shutdown(Shutdown::Both);
            }
            let _ = caller.shutdown(Shutdown::Both);
            cable.breaks.fetch_add(1, Ordering::SeqCst);
            // The other way ends here too, and hands nothing on any more.
            *cut = Some(Cut::Silent(0));
            return;
        }
        if !is_written {
            return;
        }
    }
    if !matches!(*now.lock().unwrap(), Some(Cut::Silent(0))) {
        let _ = to.shutdown(Shutdown::Write);
    }
}

/// All files below a folder with what is in them. Folders end with `/`.
fn all_in(top: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut all, mut folders) = (BTreeMap::new(), vec![top.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(top).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                all.insert(format!("{name}/"), Vec::new());
                folders.push(path);
            } else {
                // It can be on its way to its real name in this moment.
                all.insert(name, fs::read(path).unwrap_or_default());
            }
        }
    }
    all
}

fn random_of(state: &mut u64, below: usize) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 8) as usize % below
}

fn is_broken(shown: &Shown) -> bool {
    shown.state == TransferState::Broken
}

fn meets(one: &Computer, other: &Computer, port: u16) {
    one.engine.meets(other.says(Word::Here, port), IpAddr::V4(Ipv4Addr::LOCALHOST));
}

/// Two computers and a connection that is out since the first cut. Gives the numbers of the transfer on both.
struct Broken {
    anna: Computer,
    ben: Computer,
    wire: Wire,
    sent: u64,
    got: u64,
}

impl Broken {
    fn with(reach: Reach, files: &[(&str, Vec<u8>)], cut: Cut) -> Broken {
        let (anna, ben) = (Computer::with("Anna", reach), Computer::with("Ben", reach));
        let paths: Vec<PathBuf> = files.iter().map(|(name, content)| anna.write(name, content)).collect();
        let wire = Wire::to(ben.engine.port().unwrap(), &[cut]);
        wire.goes_out_with_the_cut();
        let sent = anna.sends_by(wire.port, &ben, &paths);
        let ask = ben.asked();
        assert_eq!(ask.here, 0);
        wire.arm();
        ben.engine.answer(ask.id, true, false).unwrap();
        for (computer, id) in [(&anna, sent), (&ben, ask.id)] {
            // With little patience it can have given up already.
            wait_for(|| computer.shown(id).filter(|shown| is_broken(shown) || shown.state == TransferState::Failed));
        }
        Broken { anna, ben, wire, sent, got: ask.id }
    }

    fn arrives(&self, files: &[(&str, &[u8])]) {
        let (sent, got) = (self.anna.ended(self.sent), self.ben.ended(self.got));
        assert_eq!((sent.state, got.state), (TransferState::Done, TransferState::Done), "{} {}", sent.problem, got.problem);
        for shown in [sent, got] {
            assert_eq!((shown.files, shown.bytes), (shown.all_files, shown.all_bytes));
        }
        self.has(files);
    }

    /// These files and nothing else, also no journal.
    fn has(&self, files: &[(&str, &[u8])]) {
        let wanted: BTreeMap<String, Vec<u8>> = files.iter().map(|(name, content)| (name.to_string(), content.to_vec())).collect();
        // What was cancelled is removed beside everything else.
        wait_for(|| {
            let names: Vec<String> = all_in(&self.ben.at("received")).into_keys().collect();
            (journals(&self.ben) == 0 && names.iter().eq(wanted.keys())).then_some(())
        });
        assert!(all_in(&self.ben.at("received")) == wanted);
    }
}

fn journals(computer: &Computer) -> usize {
    fs::read_dir(computer.at("settings/unfinished")).map_or(0, |entries| entries.count())
}

/// The folder of what is not complete.
fn stage(computer: &Computer) -> PathBuf {
    let entries = fs::read_dir(computer.at("received")).unwrap().flatten().map(|entry| entry.path());
    entries.filter(|path| path.to_string_lossy().ends_with(".uniview-part")).last().unwrap()
}

fn breaks_at_random(seed: u64) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let (anna, ben) = (Computer::new("Anna"), Computer::new("Ben"));
    for (name, size) in [("large", 2 << 20), ("small", 60_000), ("other", 1 << 20), ("middle", 256 << 10)] {
        let size = size + random_of(&mut state, 3) * random_of(&mut state, 200_000);
        anna.write(&format!("things/{name}/{name}.bin"), noise(size));
    }
    for number in 0..90 {
        anna.write(&format!("things/many/{number}.txt"), format!("{seed} {number}"));
    }
    anna.write("things/empty.txt", "");
    fs::create_dir_all(anna.at("things/nothing in it")).unwrap();
    let cuts: Vec<Cut> = (0..7)
        .map(|_| {
            // Some of them are in what is said before the files, and in the last word.
            let after = match random_of(&mut state, 4) {
                0 => random_of(&mut state, 2_000),
                1 => random_of(&mut state, 9_000),
                _ => random_of(&mut state, 900_000),
            };
            // Silence in the middle of the handshake is only noticed after ten seconds: no time for that here.
            if random_of(&mut state, 3) == 0 && after > 9_000 {
                Cut::Silent(after)
            } else {
                Cut::Both(after)
            }
        })
        .collect();
    let wire = Wire::to(ben.engine.port().unwrap(), &cuts);
    let id = anna.sends_by(wire.port, &ben, &[anna.at("things")]);
    let ask = ben.asked();
    wire.arm();
    ben.engine.answer(ask.id, true, false).unwrap();
    let (sent, got) = (anna.ended(id), ben.ended(ask.id));
    let about = format!("seed {seed}, {cuts:?}, {} breaks: {} {}", wire.breaks(), sent.problem, got.problem);
    assert_eq!((sent.state, got.state), (TransferState::Done, TransferState::Done), "{about}");
    for shown in [sent, got] {
        assert_eq!((shown.files, shown.bytes), (shown.all_files, shown.all_bytes), "{about}");
    }
    assert!(all_in(&anna.at("things")) == all_in(&ben.at("received/things")), "{about}");
    assert_eq!(fs::read_dir(ben.at("received")).unwrap().count(), 1, "{about}");
    assert_eq!(journals(&ben), 0);
    assert!(wire.breaks() > 0, "{about}");
    assert!(ben.engine.state().asks.is_empty());
}

#[test]
fn all_arrives_wherever_it_breaks() {
    thread::scope(|scope| (1..=8).for_each(|seed| drop(scope.spawn(move || breaks_at_random(seed)))));
}

/// The same for longer: `cargo test nearby::breaks::many -- --ignored`
#[test]
#[ignore = "takes a minute"]
fn many_breaks() {
    for start in (100..220).step_by(12) {
        thread::scope(|scope| (start..start + 12).for_each(|seed| drop(scope.spawn(move || breaks_at_random(seed)))));
    }
}

const LARGE: usize = (3 << 20) + 77;

fn three() -> [(&'static str, Vec<u8>); 3] {
    [("first.bin", noise(300_000)), ("large.bin", noise(LARGE)), ("last.txt", b"last".to_vec())]
}

/// So that the first file is there, and a part of the second.
const MIDDLE: Cut = Cut::Both(300_000 + (2 << 20));

/// Somebody comes back with these keys and this secret, and gives the kind of the answer.
fn comes_back(to: &Computer, keys: &Keys, secret: &Secret) -> Vec<(u8, Vec<u8>)> {
    let soon = Instant::now() + Duration::from_secs(20);
    let stream = TcpStream::connect(("127.0.0.1", to.engine.port().unwrap())).unwrap();
    let mut link = secure::call(stream, keys, secure::VERSION, soon).unwrap();
    list::come_back(&mut link.mouth, secret).unwrap();
    std::iter::from_fn(|| link.ears.hear().ok()).collect()
}

#[test]
fn only_the_same_computer_with_the_same_secret_goes_on() {
    let files = three();
    let broken = Broken::with(Reach::SELF, &files, MIDDLE);
    let secret = match Journal::load_all(&broken.ben.at("settings/unfinished")).pop().unwrap().notes[0] {
        Note::Secret(secret) => secret,
        _ => panic!("the secret is the first note"),
    };
    let anna = kept::keys(&broken.anna.at("settings")).unwrap();
    let eve = kept::keys(&broken.anna.at("eve")).unwrap();
    let mut other = secret;
    other[31] ^= 1;
    for (keys, secret) in [(&eve, &secret), (&anna, &other), (&eve, &other)] {
        assert_eq!(comes_back(&broken.ben, keys, secret), [(NO, Vec::new())]);
    }
    assert!(broken.ben.shown(broken.got).is_some_and(|shown| is_broken(&shown)));
    // Somebody else at the address of the other one gets nothing, and it goes on with the right one.
    let eve = Computer::new("Ben");
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let keys = kept::keys(&eve.at("settings")).unwrap();
    let impostor = thread::spawn(move || {
        let soon = Instant::now() + Duration::from_secs(20);
        let mut link = secure::answer(door.accept().unwrap().0, &keys, secure::VERSION, soon).unwrap();
        link.ears.hear().is_err()
    });
    meets(&broken.anna, &broken.ben, port);
    assert!(impostor.join().unwrap());
    broken.wire.is_good_again();
    broken.arrives(&files.each_ref().map(|(name, content)| (*name, &content[..])));
}

#[test]
fn files_that_were_changed_meanwhile_come_again() {
    let files = [("whole.bin", noise(400_000)), ("gone.txt", b"gone".to_vec()), ("large.bin", noise(LARGE)), ("last.txt", b"last".to_vec())];
    let broken = Broken::with(Reach::SELF, &files, Cut::Both(400_000 + (2 << 20)));
    assert_eq!(broken.ben.shown(broken.got).unwrap().files, 2);
    let (whole, last) = (noise(350_000), b"another end");
    broken.anna.write("whole.bin", &whole);
    broken.anna.write("last.txt", last);
    // What is whole there does not have to be here any more.
    fs::remove_file(broken.anna.at("gone.txt")).unwrap();
    // As if nothing had happened: the same size and time. Its checksum tells.
    let time = fs::metadata(broken.anna.at("large.bin")).unwrap().modified().unwrap();
    let large: Vec<u8> = files[2].1.iter().map(|byte| byte ^ 1).collect();
    let path = broken.anna.write("large.bin", &large);
    fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(time).unwrap();
    broken.wire.is_good_again();
    broken.arrives(&[("whole.bin", &whole), ("gone.txt", b"gone"), ("large.bin", &large), ("last.txt", last)]);
}

#[test]
fn the_large_file_in_the_middle_does_not_begin_again() {
    let files = three();
    let broken = Broken::with(Reach::SELF, &files, MIDDLE);
    let before = fs::metadata(stage(&broken.ben).join("large.bin")).unwrap().len();
    assert!(before >= 1 << 20 && before < LARGE as u64, "{before}");
    // The rest fits into this, the whole file does not.
    let rest = LARGE - (1 << 20) + 50_000;
    broken.wire.cable.cuts.lock().unwrap().push_back(Cut::Both(rest));
    broken.wire.is_good_again();
    broken.arrives(&files.each_ref().map(|(name, content)| (*name, &content[..])));
    assert_eq!(broken.wire.breaks(), 1);
}

#[test]
fn goes_on_after_the_receiver_was_closed() {
    let files = three();
    let mut broken = Broken::with(Reach::SELF, &files, MIDDLE);
    broken.ben.starts_again();
    assert!(broken.ben.engine.state().transfers.is_empty() && journals(&broken.ben) == 1);
    // Meanwhile one file was damaged, and there is one that nobody knows.
    let stage = stage(&broken.ben);
    let mut first = files[0].1.clone();
    first[200_000] ^= 1;
    fs::write(stage.join("first.bin"), first).unwrap();
    fs::write(stage.join("strange.txt"), "strange").unwrap();
    // It has another port now.
    meets(&broken.anna, &broken.ben, broken.ben.engine.port().unwrap());
    broken.got = wait_for(|| broken.ben.engine.state().transfers.first().map(|shown| shown.id));
    broken.arrives(&files.each_ref().map(|(name, content)| (*name, &content[..])));
    let state = broken.ben.engine.state();
    assert!(state.asks.is_empty() && state.transfers.len() == 1 && state.transfers[0].name == "Anna");
}

#[test]
fn goes_on_when_the_same_is_sent_again() {
    // First while the one who receives still waits, then after both were closed.
    for is_closed in [false, true] {
        let files = three();
        let mut broken = Broken::with(Reach::SELF, &files, MIDDLE);
        broken.anna.starts_again();
        if is_closed {
            broken.ben.starts_again();
        }
        let paths: Vec<PathBuf> = files.iter().map(|(name, _)| broken.anna.at(name)).collect();
        broken.sent = broken.anna.sends_by(broken.ben.engine.port().unwrap(), &broken.ben, &paths);
        let ask = broken.ben.asked();
        assert_eq!((ask.here, ask.files), (1, 3));
        broken.ben.engine.answer(ask.id, true, false).unwrap();
        broken.got = ask.id;
        broken.arrives(&files.each_ref().map(|(name, content)| (*name, &content[..])));
        let state = broken.ben.engine.state();
        assert_eq!((state.transfers.len(), state.transfers[0].here), (1, 1), "the old one is gone");
    }
}

#[test]
fn another_list_does_not_go_on() {
    let files = three();
    let mut broken = Broken::with(Reach::SELF, &files, MIDDLE);
    broken.anna.starts_again();
    let only = broken.anna.at("first.bin");
    broken.sent = broken.anna.sends_by(broken.ben.engine.port().unwrap(), &broken.ben, &[only]);
    let ask = broken.ben.asked();
    assert_eq!(ask.here, 0);
    broken.ben.engine.answer(ask.id, true, false).unwrap();
    assert_eq!(broken.ben.ended(ask.id).state, TransferState::Done);
    assert!(broken.ben.shown(broken.got).is_some_and(|shown| is_broken(&shown)));
    assert!(fs::read(broken.ben.at("received/first.bin")).unwrap() == files[0].1);
}

/// What is cancelled while there is no connection is gone here at once, and there as soon as it hears of it.
#[test]
fn a_break_can_be_cancelled() {
    for is_sender in [true, false] {
        let broken = Broken::with(Reach::SELF, &three(), MIDDLE);
        let (one, other) = ((&broken.anna, broken.sent), (&broken.ben, broken.got));
        let ((here, id), (there, its)) = if is_sender { (one, other) } else { (other, one) };
        here.engine.cancel(id);
        assert_eq!(here.shown(id).unwrap().state, TransferState::Cancelled);
        assert!(there.shown(its).is_some_and(|shown| is_broken(&shown)));
        if !is_sender {
            broken.has(&[]);
        }
        broken.wire.is_good_again();
        let ended = there.ended(its);
        assert_eq!((ended.state, here.shown(id).unwrap().state), (TransferState::Cancelled, TransferState::Cancelled));
        broken.has(&[]);
    }
}

#[test]
fn gives_up_after_a_while_and_keeps_it_for_a_day() {
    let patience = Duration::from_millis(600);
    let files = three();
    let mut broken = Broken::with(Reach { patience, ..Reach::SELF }, &files, MIDDLE);
    for (computer, id) in [(&broken.anna, broken.sent), (&broken.ben, broken.got)] {
        let ended = computer.ended(id);
        assert!(ended.state == TransferState::Failed && ended.problem.contains("did not come back"), "{}", ended.problem);
    }
    let stage = stage(&broken.ben);
    assert!(stage.is_dir() && journals(&broken.ben) == 1);
    // A day later.
    broken.ben.engine.close();
    let journal = fs::read_dir(broken.ben.at("settings/unfinished")).unwrap().next().unwrap().unwrap().path();
    let old = SystemTime::now() - Duration::from_secs(25 * 60 * 60);
    fs::OpenOptions::new().write(true).open(journal).unwrap().set_modified(old).unwrap();
    broken.ben.starts_again();
    broken.has(&[]);
    assert!(!stage.exists());
}

#[test]
fn nothing_is_kept_of_a_computer_that_is_forgotten() {
    let broken = Broken::with(Reach { patience: Duration::from_millis(300), ..Reach::SELF }, &three(), MIDDLE);
    broken.ben.ended(broken.got);
    let key = super::bytes::hex(&kept::keys(&broken.anna.at("settings")).unwrap().public);
    broken.ben.engine.forget_trusted("00").unwrap();
    assert_eq!(journals(&broken.ben), 1);
    broken.ben.engine.forget_trusted(&key).unwrap();
    broken.has(&[]);
}

#[test]
fn does_not_wait_when_the_user_is_in_a_hurry() {
    let long = Duration::from_secs(600);
    let files = three();
    let broken = Broken::with(Reach { pause: long, longest_pause: long, ..Reach::SELF }, &files, MIDDLE);
    broken.wire.is_good_again();
    thread::sleep(Duration::from_millis(200));
    assert!(broken.anna.shown(broken.sent).is_some_and(|shown| is_broken(&shown)));
    broken.anna.engine.hurry(broken.sent);
    broken.arrives(&files.each_ref().map(|(name, content)| (*name, &content[..])));
}

#[test]
fn an_old_version_and_a_new_one_understand_each_other() {
    let speaks = |version: u8| Reach { version, ..Reach::SELF };
    for (one, other) in [(1, 2), (2, 1)] {
        let (anna, ben) = (Computer::with("Anna", speaks(one)), Computer::with("Ben", speaks(other)));
        let large = noise(LARGE);
        let paths = [anna.write("large.bin", &large), anna.write("a.txt", "a")];
        let id = anna.sends(&ben, &paths);
        let ask = ben.asked();
        ben.engine.answer(ask.id, true, false).unwrap();
        assert_eq!((anna.ended(id).state, ben.ended(ask.id).state), (TransferState::Done, TransferState::Done));
        assert!(all_in(&ben.at("received")) == BTreeMap::from([("large.bin".to_string(), large), ("a.txt".to_string(), b"a".to_vec())]));
        assert_eq!(journals(&ben), 0);
    }
}

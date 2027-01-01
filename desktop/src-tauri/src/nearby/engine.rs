//! Everything that Nearby does, without the window: it is given folders and somebody who listens. So two of them can be
//! tested against each other in one computer.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rayon::ThreadPool;
use serde::Serialize;

use super::bytes::{hex, random, shown};
use super::end::{End, Reason};
use super::find::{self, is_near, Announcement, Host, Id, Word, LONGEST_NAME};
use super::kept::{self, Known, Settings};
use super::list::{self, first_names};
use super::secure::{self, end_by, hang_up, Key, Keys, Link, CANCEL, NO, PROBLEM, YES};
use super::transfer::{Shown, Transfer};
use super::{held, put, take};

/// The page hears of changes no more often than this.
const REST: Duration = Duration::from_millis(100);
/// So long somebody can think about a request. The one who sends waits a little longer.
const THINKING: Duration = Duration::from_secs(3 * 60);
const GREETING: Duration = Duration::from_secs(10);
/// For the whole list of files.
const LISTING: Duration = Duration::from_secs(120);
/// Who has not been heard for this time has gone.
const GONE: Duration = Duration::from_millis(10_500);
const MOST_OTHERS: usize = 200;
/// Transfers that have ended and were not put away.
const MOST_ENDED: usize = 50;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherShown {
    pub id: String,
    pub name: String,
    pub is_trusted: bool,
    /// Files were sent to it before. Else the user has to compare the code first.
    pub is_known: bool,
}

/// Somebody wants to send something, and the user is asked.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: u64,
    pub name: String,
    pub code: String,
    /// False while the user there still compares the codes: what is to come is not known yet, and it cannot be accepted.
    pub is_ready: bool,
    pub files: u64,
    pub bytes: u64,
    /// The first ones of what was chosen there.
    pub names: Vec<String>,
}

/// All that the page shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub is_on: bool,
    pub name: String,
    pub folder: PathBuf,
    pub trusted: Vec<Known>,
    pub known: Vec<Known>,
    pub others: Vec<OtherShown>,
    pub asks: Vec<Ask>,
    pub transfers: Vec<Shown>,
    /// Why it is not on although it should be.
    pub problem: String,
}

/// Another computer that was heard.
struct Other {
    id: Id,
    key: Key,
    name: String,
    /// It can be in several networks at once. With the time when it was last heard there.
    addresses: Vec<(SocketAddr, Instant)>,
}

impl Other {
    fn heard(&self) -> Option<Instant> {
        self.addresses.iter().map(|(_, at)| *at).max()
    }
}

struct Choice {
    is_accepted: bool,
    is_trusted: bool,
}

/// What is open while it is on.
struct Open {
    is_over: Arc<AtomicBool>,
    #[cfg_attr(not(test), allow(dead_code))]
    port: u16,
    threads: Vec<JoinHandle<()>>,
}

/// Where it listens.
#[derive(Debug, Clone, Copy)]
pub struct Reach {
    pub address: Ipv4Addr,
    /// Whether it looks for others, and lets them find this computer.
    pub finds: bool,
}

impl Reach {
    pub const NETWORK: Reach = Reach { address: Ipv4Addr::UNSPECIFIED, finds: true };
    /// For tests: nothing leaves this computer.
    #[cfg(test)]
    pub const SELF: Reach = Reach { address: Ipv4Addr::LOCALHOST, finds: false };

    fn takes(&self, from: IpAddr) -> bool {
        match from {
            IpAddr::V4(from) => is_near(from) || (self.address.is_loopback() && from.is_loopback()),
            IpAddr::V6(_) => false,
        }
    }
}

pub struct Engine {
    /// For the settings and the key.
    place: PathBuf,
    /// For received files, if the user chose no other.
    usual_folder: PathBuf,
    reach: Reach,
    id: Id,
    settings: Mutex<Settings>,
    keys: Mutex<Option<Arc<Keys>>>,
    others: Mutex<Vec<Other>>,
    asks: Mutex<Vec<(Ask, mpsc::Sender<Choice>)>>,
    transfers: Mutex<Vec<Arc<Transfer>>>,
    last_id: AtomicU64,
    limits: Mutex<Limits>,
    /// Held while it is turned on or off.
    open: Mutex<Option<Open>>,
    is_on: AtomicBool,
    /// The name has changed: the others hear of it at once.
    has_news: AtomicBool,
    problem: Mutex<String>,
    bell: SyncSender<()>,
    /// For its transfers: see there.
    #[cfg(test)]
    pub slow: AtomicU64,
}

impl Engine {
    /// `hears` gets the state whenever something has changed, on a thread of its own.
    pub fn new(place: PathBuf, usual_folder: PathBuf, reach: Reach, hears: impl Fn(&State) + Send + 'static) -> Arc<Engine> {
        // One ring is enough for all that happens until it is heard.
        let (bell, rings) = mpsc::sync_channel(1);
        let engine = Arc::new(Engine {
            settings: Mutex::new(kept::load(&place)),
            place,
            usual_folder,
            reach,
            // Without random numbers there will be no key either, and it cannot be turned on.
            id: random().unwrap_or_default(),
            keys: Mutex::default(),
            others: Mutex::default(),
            asks: Mutex::default(),
            transfers: Mutex::default(),
            last_id: AtomicU64::new(0),
            limits: Mutex::default(),
            open: Mutex::default(),
            is_on: AtomicBool::new(false),
            has_news: AtomicBool::new(false),
            problem: Mutex::default(),
            bell,
            #[cfg(test)]
            slow: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&engine);
        thread::spawn(move || {
            while rings.recv().is_ok() {
                let Some(engine) = weak.upgrade() else { return };
                hears(&engine.state());
                drop(engine);
                thread::sleep(REST);
            }
        });
        engine
    }

    fn changed(&self) {
        let _ = self.bell.try_send(());
    }

    pub fn state(&self) -> State {
        let settings = held(&self.settings).clone();
        let show = |other: &Other| OtherShown {
            id: hex(&other.id),
            name: other.name.clone(),
            is_trusted: is_in(&settings.trusted, &other.key),
            is_known: is_in(&settings.known, &other.key),
        };
        let mut others: Vec<OtherShown> = held(&self.others).iter().map(show).collect();
        others.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        State {
            is_on: self.is_on.load(Ordering::Relaxed),
            name: name_in(&settings),
            folder: settings.folder.clone().unwrap_or_else(|| self.usual_folder.clone()),
            others,
            asks: held(&self.asks).iter().map(|(ask, _)| ask.clone()).collect(),
            transfers: held(&self.transfers).iter().map(|transfer| transfer.shown()).collect(),
            problem: held(&self.problem).clone(),
            trusted: settings.trusted,
            known: settings.known,
        }
    }

    // ── Settings ───────────────────────────────────────────────────────────

    fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut settings = held(&self.settings);
        change(&mut *settings);
        let saved = kept::save(&self.place, &settings);
        drop(settings);
        self.changed();
        saved
    }

    /// Turns it on if it was on when the app was last closed.
    pub fn resume(self: &Arc<Self>) {
        let mut open = held(&self.open);
        if open.is_some() || !held(&self.settings).is_on {
            return;
        }
        match self.start() {
            Ok(started) => *open = Some(started),
            Err(words) => *held(&self.problem) = words,
        }
        self.changed();
    }

    pub fn set(self: &Arc<Self>, is_on: bool, name: &str) -> Result<(), String> {
        let mut name = shown(name, LONGEST_NAME);
        if name == kept::computer_name() {
            // It follows when the computer gets another name.
            name.clear();
        }
        let mut open = held(&self.open);
        held(&self.problem).clear();
        if is_on && open.is_none() {
            *open = Some(self.start()?);
        } else if !is_on {
            self.stop(open.take());
        }
        self.has_news.store(true, Ordering::Relaxed);
        self.change(|settings| (settings.is_on, settings.name) = (is_on, name))
    }

    pub fn set_folder(&self, folder: PathBuf) -> Result<(), String> {
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("This folder is not there. Choose another one for received files.".into());
        }
        self.change(|settings| settings.folder = Some(folder))
    }

    pub fn forget_trusted(&self, key: &str) -> Result<(), String> {
        self.change(|settings| {
            settings.trusted.retain(|one| one.key != key);
            settings.known.retain(|one| one.key != key);
        })
    }

    /// Adds a computer to one of the two lists.
    fn remember(&self, list: fn(&mut Settings) -> &mut Vec<Known>, key: &Key, name: &str) {
        let key = hex(key);
        // If it is not kept, it is asked again after the next start: no reason to stop now.
        let _ = self.change(|settings| {
            let list = list(settings);
            list.retain(|one| one.key != key);
            list.push(Known { key, name: name.to_string() });
        });
    }

    fn keys(&self) -> Result<Arc<Keys>, String> {
        let mut keys = held(&self.keys);
        if let Some(keys) = keys.as_ref() {
            return Ok(keys.clone());
        }
        let own = Arc::new(kept::keys(&self.place)?);
        *keys = Some(own.clone());
        Ok(own)
    }

    // ── On and off ─────────────────────────────────────────────────────────

    fn start(self: &Arc<Self>) -> Result<Open, String> {
        self.keys()?;
        let not_open = |error: std::io::Error| format!("UniView could not open a way for other computers: {error}");
        let door = TcpListener::bind((self.reach.address, 0)).map_err(not_open)?;
        // So that it can be closed at any time: waiting for the next call would hold it open.
        door.set_nonblocking(true).map_err(not_open)?;
        let port = door.local_addr().map_err(not_open)?.port();
        let finder = if self.reach.finds {
            let words = |error: std::io::Error| format!("UniView could not look for other computers. Another program may use the same way: {error}");
            Some(find::open().map_err(words)?)
        } else {
            None
        };
        let is_over = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let (engine, over) = (self.clone(), is_over.clone());
        threads.push(thread::spawn(move || engine.listen(&door, &over)));
        if let Some(socket) = finder {
            let (finder, over) = (Finder { engine: self.clone(), port }, is_over.clone());
            threads.push(thread::spawn(move || find::run(&socket, &over, &finder.engine.has_news, &finder)));
        }
        // What was left by an app that ended in the middle of it.
        let folder = self.state().folder;
        thread::spawn(move || take::tidy(&folder));
        self.is_on.store(true, Ordering::Relaxed);
        Ok(Open { is_over, port, threads })
    }

    /// When this returns, nothing is open any more.
    fn stop(&self, open: Option<Open>) {
        let Some(open) = open else { return };
        self.is_on.store(false, Ordering::Relaxed);
        open.is_over.store(true, Ordering::Relaxed);
        for thread in open.threads {
            let _ = thread.join();
        }
        held(&self.transfers).iter().filter(|transfer| !transfer.is_ended()).for_each(|transfer| transfer.cancel());
        // Whoever waits for an answer hears no.
        held(&self.asks).clear();
        held(&self.others).clear();
        self.changed();
    }

    /// Ends it with the app. It is on again after the next start.
    pub fn close(&self) {
        let open = held(&self.open).take();
        self.stop(open);
    }

    /// Where it can be called while it is on.
    #[cfg(test)]
    pub fn port(&self) -> Option<u16> {
        held(&self.open).as_ref().map(|open| open.port)
    }

    // ── Others ─────────────────────────────────────────────────────────────

    /// Another computer has said that it is there, or that it goes.
    pub fn meets(&self, heard: Announcement, from: IpAddr) {
        let is_own = heard.id == self.id || held(&self.keys).as_ref().is_some_and(|own| own.public == heard.key);
        if is_own {
            return;
        }
        let now = (SocketAddr::new(from, heard.port), Instant::now());
        let name = if heard.name.is_empty() { "A computer".to_string() } else { heard.name };
        let mut others = held(&self.others);
        if let Some(at) = others.iter().position(|other| other.id == heard.id) {
            let other = &mut others[at];
            // Someone else uses its number.
            if other.key != heard.key {
                return;
            }
            if heard.word == Word::Bye {
                others.remove(at);
            } else {
                other.addresses.retain(|(address, _)| *address != now.0);
                other.addresses.insert(0, now);
                other.addresses.truncate(4);
                if other.name == name {
                    return;
                }
                other.name = name;
            }
        } else {
            if heard.word == Word::Bye {
                return;
            }
            // Its app was started again.
            others.retain(|other| other.key != heard.key);
            if others.len() >= MOST_OTHERS {
                return;
            }
            others.push(Other { id: heard.id, key: heard.key, name, addresses: vec![now] });
        }
        drop(others);
        self.changed();
    }

    fn forgets_the_gone(&self) {
        let mut others = held(&self.others);
        let before = others.len();
        others.retain(|other| other.heard().is_some_and(|at| at.elapsed() < GONE));
        let is_less = others.len() < before;
        drop(others);
        if is_less {
            self.changed();
        }
    }

    // ── Sending ────────────────────────────────────────────────────────────

    fn add(&self, name: String, is_sending: bool, id: u64) -> Arc<Transfer> {
        let transfer = Arc::new(Transfer::new(id, name, is_sending, self.bell.clone()));
        #[cfg(test)]
        transfer.slow.store(self.slow.load(Ordering::Relaxed), Ordering::Relaxed);
        let mut transfers = held(&self.transfers);
        while transfers.len() >= MOST_ENDED {
            let Some(oldest) = transfers.iter().position(|transfer| transfer.is_ended()) else { break };
            transfers.remove(oldest);
        }
        transfers.push(transfer.clone());
        drop(transfers);
        self.changed();
        transfer
    }

    fn next_id(&self) -> u64 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Begins to send, and gives the number of it.
    pub fn send(self: &Arc<Self>, to: &str, paths: Vec<PathBuf>) -> Result<u64, String> {
        if !self.is_on.load(Ordering::Relaxed) {
            return Err("Turn Nearby on first.".into());
        }
        if paths.is_empty() {
            return Err("Choose the files to send first.".into());
        }
        let others = held(&self.others);
        let other = others.iter().find(|other| hex(&other.id) == to).ok_or("This computer is not there any more.")?;
        let (name, key) = (other.name.clone(), other.key);
        let addresses: Vec<SocketAddr> = other.addresses.iter().map(|(address, _)| *address).collect();
        drop(others);
        let transfer = self.add(name, true, self.next_id());
        let id = transfer.id;
        let engine = self.clone();
        thread::spawn(move || transfer.finish(engine.deliver(&addresses, &key, &paths, &transfer)));
        Ok(id)
    }

    fn deliver(&self, addresses: &[SocketAddr], key: &Key, paths: &[PathBuf], transfer: &Transfer) -> Result<(Vec<String>, String), End> {
        let found = list::gather(paths, &|| !transfer.is_cancelled())?;
        transfer.expects(list::files_in(&found.items).len() as u64, found.bytes);
        let own = self.keys().map_err(|words| End::own(words, Reason::Other))?;
        let pool = pool()?;
        let stream = reach(addresses)?;
        let mut link = match secure::call(stream, &own, Instant::now() + GREETING) {
            // It hangs up at once when it has too many calls.
            Err(End::Closed) => return Err(End::Busy),
            link => link?,
        };
        if link.key != *key {
            return Err(End::NotIt);
        }
        transfer.has_code(&link.code);
        let settings = held(&self.settings).clone();
        let is_known = is_in(&settings.known, key);
        list::introduce(&mut link.mouth, &name_in(&settings), is_known)?;
        if !is_known {
            transfer.asks_for_code(settings.is_name_of_other(&transfer.name, &hex(key)));
            confirmed(&mut link, transfer)?;
            self.remember(|settings| &mut settings.known, key, &transfer.name);
        }
        list::send(&mut link.mouth, &found.items)?;
        let until = Instant::now() + THINKING + Duration::from_secs(30);
        if !secure::wait(&link.stream, until, || !transfer.is_cancelled())? {
            let _ = link.mouth.say(CANCEL, &[]);
            hang_up(&link.stream);
            return Err(End::Cancelled);
        }
        link.ears.until(Some(Instant::now() + GREETING));
        match link.ears.hear()? {
            (YES, _) => {}
            (kind, what) => return Err(end_by(kind, &what)),
        }
        transfer.begins();
        let unread = put::send(link, &found, transfer, &pool)?;
        Ok((Vec::new(), left_out(&unread, found.left_out)))
    }

    // ── Receiving ──────────────────────────────────────────────────────────

    fn listen(self: &Arc<Self>, door: &TcpListener, is_over: &AtomicBool) {
        while !is_over.load(Ordering::Relaxed) {
            let (stream, from) = match door.accept() {
                Ok((stream, from)) => (stream, from.ip()),
                // Nobody calls, or whoever did has hung up again.
                Err(_) => {
                    thread::sleep(REST);
                    continue;
                }
            };
            // Hung up without a word: a stranger learns nothing.
            if !self.reach.takes(from) || !held(&self.limits).admits(from, Instant::now()) {
                continue;
            }
            let engine = self.clone();
            thread::spawn(move || {
                if stream.set_nonblocking(false).is_ok() {
                    engine.greet(stream, from);
                }
                held(&engine.limits).leaves(from);
            });
        }
    }

    /// Hears what somebody wants to send, asks the user, and receives it.
    fn greet(&self, stream: TcpStream, from: IpAddr) {
        let Ok(own) = self.keys() else { return };
        // Before it is known who calls and what for, the user hears nothing of it.
        let Ok(mut link) = secure::answer(stream, &own, Instant::now() + GREETING) else { return };
        let Ok((name, is_known)) = list::meet(&mut link.ears) else { return };
        let name = Some(shown(&name, LONGEST_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| "A computer".into());
        let mut ask = Ask { id: self.next_id(), name: name.clone(), code: link.code.clone(), ..Ask::default() };
        let refuse = |mut link: Link, is_by_user: bool| {
            if is_by_user {
                held(&self.limits).refuses(from, Instant::now());
            }
            let _ = link.mouth.say(NO, &[]);
            hang_up(&link.stream);
        };
        let mut question = None;
        if !is_known {
            // The user there compares the codes first, so this screen has to show it too: also for a trusted computer.
            let asked = self.asks(ask.clone());
            match asked.hears(&link.stream, THINKING + Duration::from_secs(30)) {
                Heard::Word => question = Some(asked),
                Heard::Answer(_) => return refuse(link, true),
                Heard::Nothing => return refuse(link, false),
            }
        }
        link.ears.until(Some(Instant::now() + LISTING));
        let offer = match list::receive(&mut link.ears) {
            // The codes were not the same, or the user there has thought better of it.
            Err(End::Withdrawn | End::Closed) => return,
            offer => offer,
        };
        let Some((offer, places)) = offer.ok().and_then(|offer| list::local(&offer.items).map(|places| (offer, places))) else {
            let _ = link.mouth.say(PROBLEM, &[Reason::List.byte()]);
            return hang_up(&link.stream);
        };
        let files = list::files_in(&offer.items).len() as u64;
        let id = ask.id;
        let is_trusted = is_in(&held(&self.settings).trusted, &link.key);
        if !is_trusted {
            (ask.is_ready, ask.files, ask.bytes, ask.names) = (true, files, offer.bytes, first_names(&offer.items, 5));
            let asked = match question.take() {
                Some(asked) => {
                    asked.turns_into(ask);
                    asked
                }
                None => self.asks(ask),
            };
            match asked.hears(&link.stream, THINKING) {
                Heard::Answer(Choice { is_accepted: true, is_trusted }) => {
                    if is_trusted {
                        self.remember(|settings| &mut settings.trusted, &link.key, &name);
                    }
                }
                Heard::Answer(_) => return refuse(link, true),
                // Something that is said now can only be that it is cancelled.
                Heard::Word | Heard::Nothing => return refuse(link, false),
            }
        }
        drop(question);
        // It can have been turned off in this moment.
        if !self.is_on.load(Ordering::Relaxed) {
            let _ = link.mouth.say(NO, &[]);
            return;
        }
        let transfer = self.add(name, false, id);
        transfer.expects(files, offer.bytes);
        transfer.has_code(&link.code);
        transfer.begins();
        let folder = self.state().folder;
        let received = pool().and_then(|pool| take::receive(link, &offer, &places, &folder, &transfer, &pool));
        transfer.finish(received.map(|received| {
            let made: Vec<String> = received.made.iter().map(|path| path.to_string_lossy().into_owned()).collect();
            (made, left_out(&received.left_out, 0))
        }));
    }

    /// Puts a request in front of the user. It goes away with what this gives.
    fn asks(&self, ask: Ask) -> Asked<'_> {
        let id = ask.id;
        let (answers, answer) = mpsc::channel();
        held(&self.asks).push((ask, answers));
        self.changed();
        Asked { engine: self, id, answer }
    }

    // ── What the user does ─────────────────────────────────────────────────

    pub fn answer(&self, id: u64, is_accepted: bool, is_trusted: bool) -> Result<(), String> {
        let mut asks = held(&self.asks);
        let at = asks.iter().position(|(ask, _)| ask.id == id).ok_or("This request is not there any more.")?;
        if is_accepted && !asks[at].0.is_ready {
            return Err("It is not known yet what comes. First the number is compared on the other computer.".into());
        }
        let (_, answers) = asks.remove(at);
        drop(asks);
        self.changed();
        answers.send(Choice { is_accepted, is_trusted }).map_err(|_| "This request is not there any more.".to_string())
    }

    /// Whether both screens show the same code. If not, nothing is sent.
    pub fn confirm(&self, id: u64, is_same: bool) -> Result<(), String> {
        let transfer = held(&self.transfers).iter().find(|transfer| transfer.id == id).cloned();
        let transfer = transfer.filter(|transfer| !transfer.is_ended()).ok_or("This is not going on any more.")?;
        if !is_same {
            transfer.cancel();
        } else if !transfer.confirm() {
            return Err("There is nothing to confirm.".into());
        }
        Ok(())
    }

    pub fn cancel(&self, id: u64) {
        if let Some(transfer) = held(&self.transfers).iter().find(|transfer| transfer.id == id && !transfer.is_ended()) {
            transfer.cancel();
        }
    }

    pub fn forget_transfer(&self, id: u64) {
        held(&self.transfers).retain(|transfer| transfer.id != id || !transfer.is_ended());
        self.changed();
    }
}

/// A request that the user sees.
struct Asked<'a> {
    engine: &'a Engine,
    id: u64,
    answer: mpsc::Receiver<Choice>,
}

enum Heard {
    /// The other end says something.
    Word,
    /// The user does.
    Answer(Choice),
    /// Nobody did in time, or the other end has hung up, or it was turned off.
    Nothing,
}

impl Asked<'_> {
    fn hears(&self, stream: &TcpStream, longest: Duration) -> Heard {
        let mut choice = None;
        let waited = secure::wait(stream, Instant::now() + longest, || match self.answer.try_recv() {
            Ok(given) => {
                choice = Some(given);
                false
            }
            // It can have been turned off since the other end called.
            Err(TryRecvError::Empty) => self.engine.is_on.load(Ordering::Relaxed),
            Err(TryRecvError::Disconnected) => false,
        });
        match (waited, choice) {
            (Ok(true), _) => Heard::Word,
            (Ok(false), Some(choice)) => Heard::Answer(choice),
            _ => Heard::Nothing,
        }
    }

    /// Now it is known what comes. If the user has refused it in this moment, it is not there again.
    fn turns_into(&self, full: Ask) {
        if let Some((ask, _)) = held(&self.engine.asks).iter_mut().find(|(ask, _)| ask.id == self.id) {
            *ask = full;
        }
        self.engine.changed();
    }
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        held(&self.engine.asks).retain(|(ask, _)| ask.id != self.id);
        self.engine.changed();
    }
}

/// What the thread that looks for others needs.
struct Finder {
    engine: Arc<Engine>,
    port: u16,
}

impl Host for Finder {
    fn says(&self, word: Word) -> Vec<u8> {
        let engine = &self.engine;
        let key = held(&engine.keys).as_ref().map_or([0; 32], |own| own.public);
        Announcement { word, id: engine.id, key, port: self.port, name: name_in(&held(&engine.settings)) }.pack()
    }

    fn hears(&self, announcement: Announcement, from: Ipv4Addr) {
        self.engine.meets(announcement, IpAddr::V4(from));
    }

    fn looks_around(&self) {
        self.engine.forgets_the_gone();
    }
}

fn is_in(list: &[Known], key: &Key) -> bool {
    let key = hex(key);
    list.iter().any(|one| one.key == key)
}

/// Waits until the user has compared the codes. Everything else ends it, also anything that the other end says: there is
/// nothing yet that it could answer.
fn confirmed(link: &mut Link, transfer: &Transfer) -> Result<(), End> {
    let waited = secure::wait(&link.stream, Instant::now() + THINKING, || !transfer.is_cancelled() && !transfer.is_confirmed());
    let end = match waited {
        Ok(true) => {
            link.ears.until(Some(Instant::now() + GREETING));
            let (kind, what) = link.ears.hear()?;
            return Err(end_by(kind, &what));
        }
        Ok(false) if !transfer.is_cancelled() => return Ok(()),
        Ok(false) => End::Cancelled,
        Err(End::Late) => End::own("Nobody said that the numbers are the same, so nothing was sent.", Reason::Other),
        Err(end) => return Err(end),
    };
    let _ = link.mouth.say(CANCEL, &[]);
    hang_up(&link.stream);
    Err(end)
}

fn name_in(settings: &Settings) -> String {
    if settings.name.is_empty() {
        kept::computer_name()
    } else {
        settings.name.clone()
    }
}

/// Threads for one transfer: it does not take them from others, and others do not hold it up.
fn pool() -> Result<ThreadPool, End> {
    let threads = thread::available_parallelism().map_or(2, |threads| threads.get()).clamp(2, 8);
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|error| End::own(format!("The computer is too busy: {error}"), Reason::Other))
}

/// Calls at the first address that answers.
fn reach(addresses: &[SocketAddr]) -> Result<TcpStream, End> {
    addresses.iter().find_map(|address| TcpStream::connect_timeout(address, Duration::from_secs(3)).ok()).ok_or(End::Unreachable)
}

/// What did not come along, in words. Empty when all did.
fn left_out(names: &[String], others: u64) -> String {
    let mut words = Vec::new();
    match names {
        [] => {}
        [one] => words.push(format!("“{one}” could not be read and was left out.")),
        [first, ..] => words.push(format!("{} files could not be read and were left out, for example “{first}”.", names.len())),
    }
    if others > 0 {
        words.push(format!("{others} links or folders that cannot be read were left out."));
    }
    words.join(" ")
}

// ── Against floods ─────────────────────────────────────────────────────────

/// How often others may call.
#[derive(Default)]
struct Limits {
    open: usize,
    by: HashMap<IpAddr, Caller>,
}

#[derive(Default)]
struct Caller {
    open: usize,
    calls: Vec<Instant>,
    refused: Vec<Instant>,
}

impl Limits {
    const OPEN: usize = 4;
    const OPEN_EACH: usize = 2;
    const CALLS: usize = 12;
    const MINUTE: Duration = Duration::from_secs(60);
    /// Who was refused so often in ten minutes is not heard for a while.
    const REFUSED: usize = 3;
    const PAUSE: Duration = Duration::from_secs(10 * 60);
    const ADDRESSES: usize = 1000;

    fn admits(&mut self, from: IpAddr, now: Instant) -> bool {
        self.by.retain(|_, caller| {
            caller.calls.retain(|at| now.saturating_duration_since(*at) < Self::MINUTE);
            caller.refused.retain(|at| now.saturating_duration_since(*at) < Self::PAUSE);
            caller.open > 0 || !caller.calls.is_empty() || !caller.refused.is_empty()
        });
        if self.open >= Self::OPEN || self.by.len() >= Self::ADDRESSES {
            return false;
        }
        let caller = self.by.entry(from).or_default();
        if caller.open >= Self::OPEN_EACH || caller.calls.len() >= Self::CALLS || caller.refused.len() >= Self::REFUSED {
            return false;
        }
        caller.calls.push(now);
        caller.open += 1;
        self.open += 1;
        true
    }

    fn leaves(&mut self, from: IpAddr) {
        self.open = self.open.saturating_sub(1);
        if let Some(caller) = self.by.get_mut(&from) {
            caller.open = caller.open.saturating_sub(1);
        }
    }

    fn refuses(&mut self, from: IpAddr, now: Instant) {
        self.by.entry(from).or_default().refused.push(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_is_not_heard() {
        let mut limits = Limits::default();
        let now = Instant::now();
        let from = |last: u8| IpAddr::from([192, 168, 1, last]);
        assert!(limits.admits(from(1), now) && limits.admits(from(1), now));
        assert!(!limits.admits(from(1), now), "no more than two at once from one");
        assert!(limits.admits(from(2), now) && limits.admits(from(3), now));
        assert!(!limits.admits(from(4), now), "no more than four at once");
        [1, 1, 2, 3].map(from).into_iter().for_each(|address| limits.leaves(address));
        for _ in 0..Limits::CALLS - 2 {
            assert!(limits.admits(from(1), now));
            limits.leaves(from(1));
        }
        assert!(!limits.admits(from(1), now), "no more than twelve in a minute");
        assert!(limits.admits(from(1), now + Limits::MINUTE));
        limits.leaves(from(1));
        (0..Limits::REFUSED).for_each(|_| limits.refuses(from(5), now));
        assert!(!limits.admits(from(5), now + Limits::MINUTE), "whoever was refused three times");
        assert!(limits.admits(from(5), now + Limits::PAUSE));
    }

    #[test]
    fn only_near_computers_may_call() {
        let far: IpAddr = "8.8.8.8".parse().unwrap();
        let near: IpAddr = "192.168.0.9".parse().unwrap();
        let own: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(Reach::NETWORK.takes(near) && !Reach::NETWORK.takes(far) && !Reach::NETWORK.takes(own));
        assert!(Reach::SELF.takes(own) && !Reach::SELF.takes(far) && !Reach::SELF.takes("::1".parse().unwrap()));
    }

    #[test]
    fn says_what_was_left_out() {
        assert_eq!(left_out(&[], 0), "");
        assert_eq!(left_out(&["a".into()], 0), "“a” could not be read and was left out.");
        assert!(left_out(&["a".into(), "b".into()], 3).starts_with("2 files"));
    }
}

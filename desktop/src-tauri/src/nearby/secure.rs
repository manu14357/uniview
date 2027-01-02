//! The connection between two computers. All of it is encrypted, and each end knows the other one by its key.
//!
//! It begins with a handshake of the Noise protocol (`XX`: both show their keys, encrypted). Then both draw a number.
//! The one that called first sends only a checksum of its own, so that neither end, nor anyone between them, can choose a
//! number that fits to that of the other. Both numbers and the handshake make the code that the two screens show.
//! Someone between them has two handshakes, and so the two screens show two codes.
//!
//! In the handshake each end also says which version it speaks. 2.5.1 says nothing there and does not look at it either,
//! so that is version 1. It is sealed like the keys: nobody between them can make it another one.
//!
//! After that each message is: its kind (1 byte), how long the sealed part is (2 bytes), the sealed part. The kind can be
//! seen, but it cannot be changed. The messages have a running number, which is part of the seal: none can be left
//! out, repeated or put elsewhere.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use snow::params::{DHChoice, HashChoice, NoiseParams};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::Hash;
use snow::{Builder, StatelessTransportState};

use super::bytes::random;
use super::end::{broken, End, Reason};

const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
/// Another version of what follows gets another one: then the handshake fails, and not something after it.
const PROLOGUE: &[u8] = b"UniView Nearby 1";

/// What this UniView speaks, and the first version that can go on after a break.
pub const VERSION: u8 = 2;
pub const GOES_ON: u8 = 2;

/// The longest sealed part, and what of it is the seal.
const LONGEST: usize = 65_535;
const SEAL: usize = 16;
const HEAD: usize = 3;
/// So much fits into one message.
pub const MOST: usize = LONGEST - SEAL;
/// A whole message with its head.
pub const WHOLE: usize = HEAD + LONGEST;

/// Nobody is silent for so long: when there is nothing to say, both say `TICK` every few seconds.
pub const SILENCE: Duration = Duration::from_secs(60);
/// So long one write may take.
const STUCK: Duration = Duration::from_secs(30);
/// How often whoever waits for the other end looks whether this one has hung up.
const LOOK: Duration = Duration::from_millis(200);

// The kinds of messages.
/// A piece of the files or of their list.
pub const BYTES: u8 = 0;
pub const CANCEL: u8 = 1;
/// With a `Reason`.
pub const PROBLEM: u8 = 2;
pub const TICK: u8 = 3;
pub const YES: u8 = 4;
pub const NO: u8 = 5;
/// Everything has arrived and is stored.
pub const DONE: u8 = 6;

pub type Key = [u8; 32];
/// Known only to the two ends of one transfer.
pub type Secret = [u8; 32];
/// Messages have running numbers, so several of them can be sealed or opened at the same time.
pub type Lock = Arc<StatelessTransportState>;
/// True when a connection is over for this end. On Windows closing it does not wake a thread that waits for the other end.
pub type HungUp = Arc<AtomicBool>;

/// What a computer is known by. The secret half never leaves it.
pub struct Keys {
    secret: Key,
    pub public: Key,
}

impl Keys {
    pub fn of(secret: Key) -> Result<Keys, String> {
        let mut curve = DefaultResolver.resolve_dh(&DHChoice::Curve25519).ok_or("The encryption is not there.")?;
        curve.set(&secret);
        let public = curve.pubkey().try_into().map_err(|_| "The key could not be made.")?;
        Ok(Keys { secret, public })
    }

    pub fn secret(&self) -> &Key {
        &self.secret
    }
}

/// Takes as long whether the first byte is another one or the last.
pub fn is_same(one: &Secret, other: &Secret) -> bool {
    let difference = one.iter().zip(other).fold(0, |all, (one, other)| all | (one ^ other));
    std::hint::black_box(difference) == 0
}

// ── Checksums ──────────────────────────────────────────────────────────────

fn new_hash() -> Box<dyn Hash> {
    DefaultResolver.resolve_hash(&HashChoice::Blake2b).expect("snow is built with BLAKE2")
}

fn end_of_hash(mut hash: Box<dyn Hash>) -> [u8; 32] {
    let mut whole = [0; 64];
    hash.result(&mut whole);
    let mut half = [0; 32];
    half.copy_from_slice(&whole[..32]);
    half
}

pub fn checksum(pieces: &[&[u8]]) -> [u8; 32] {
    let mut hash = new_hash();
    pieces.iter().for_each(|piece| hash.input(piece));
    end_of_hash(hash)
}

/// The pieces of a file whose checksums are made at the same time.
const LEAF: usize = 256 << 10;

/// The checksum of a file: that of the checksums of its pieces.
pub struct Sum(Box<dyn Hash>);

impl Sum {
    pub fn new() -> Sum {
        Sum(new_hash())
    }

    /// All blocks but the last one have to be whole pieces long.
    pub fn add(&mut self, block: &[u8]) {
        self.add_leaves(&leaves_of(block));
    }

    /// The same, with what `leaves_of` gave for the block: so it can go into two checksums.
    pub fn add_leaves(&mut self, leaves: &[[u8; 32]]) {
        leaves.iter().for_each(|leaf| self.0.input(leaf));
    }

    pub fn end(self) -> [u8; 32] {
        end_of_hash(self.0)
    }
}

pub fn leaves_of(block: &[u8]) -> Vec<[u8; 32]> {
    if block.len() <= LEAF {
        return block.chunks(LEAF).map(|leaf| checksum(&[leaf])).collect();
    }
    block.par_chunks(LEAF).map(|leaf| checksum(&[leaf])).collect()
}

pub fn sum_of(content: &[u8]) -> [u8; 32] {
    let mut sum = Sum::new();
    sum.add(content);
    sum.end()
}

// ── Messages ───────────────────────────────────────────────────────────────

fn seal_one(lock: &StatelessTransportState, number: u64, kind: u8, what: &[u8], out: &mut [u8]) -> Result<(), End> {
    let (head, sealed) = out.split_at_mut(HEAD);
    let length = lock.write_message_with_additional_data(number, &[kind], what, sealed).map_err(|_| End::Nonsense)?;
    let [low, high] = (length as u16).to_le_bytes();
    head.copy_from_slice(&[kind, low, high]);
    Ok(())
}

/// Seals something as messages that begin with this number. Gives them, and how many there are.
pub fn seal(lock: &StatelessTransportState, first: u64, kind: u8, what: &[u8]) -> Result<(Vec<u8>, u64), End> {
    let count = what.len().div_ceil(MOST).max(1);
    let mut out = vec![0; what.len() + count * (HEAD + SEAL)];
    if count == 1 {
        seal_one(lock, first, kind, what, &mut out)?;
    } else {
        let pieces = out.par_chunks_mut(WHOLE).zip(what.par_chunks(MOST)).enumerate();
        pieces.try_for_each(|(at, (out, what))| seal_one(lock, first + at as u64, kind, what, out))?;
    }
    Ok((out, count as u64))
}

/// How long the sealed part is that belongs to a head.
fn length_of(head: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([head[1], head[2]]))
}

/// How many bytes at the start are whole messages, and how many messages.
pub fn whole_in(bytes: &[u8]) -> (usize, u64) {
    let (mut end, mut count) = (0, 0);
    while let Some(head) = bytes.get(end..end + HEAD) {
        let next = end + HEAD + length_of(head);
        if next > bytes.len() {
            break;
        }
        end = next;
        count += 1;
    }
    (end, count)
}

/// Opens whole messages on the way from the sender. Gives the bytes of the files in them, and what ends them if something does.
pub fn open(lock: &StatelessTransportState, first: u64, sealed: &[u8]) -> (Vec<u8>, Option<End>) {
    let mut out = vec![0; sealed.len()];
    let (mut filled, mut at, mut number) = (0, 0, first);
    let mut end = None;
    while let Some(head) = sealed.get(at..at + HEAD) {
        let (kind, from) = (head[0], at + HEAD);
        at = from + length_of(head);
        let opened = sealed.get(from..at).and_then(|message| lock.read_message_with_additional_data(number, &[kind], message, &mut out[filled..]).ok());
        let Some(count) = opened else {
            end = Some(End::Nonsense);
            break;
        };
        number += 1;
        match kind {
            BYTES => filled += count,
            TICK => {}
            _ => {
                end = Some(end_by(kind, &out[filled..filled + count]));
                break;
            }
        }
    }
    out.truncate(filled);
    (out, end)
}

/// What a message means that is not one of those that are expected.
pub fn end_by(kind: u8, what: &[u8]) -> End {
    match kind {
        CANCEL => End::Withdrawn,
        PROBLEM => End::Told(Reason::of_byte(what.first().copied().unwrap_or(0))),
        NO => End::Refused,
        _ => End::Nonsense,
    }
}

/// Waits for what the other end says next, and gives how much of it was read.
pub fn read_some(mut stream: &TcpStream, out: &mut [u8], until: Option<Instant>, hung_up: &AtomicBool) -> Result<usize, End> {
    let silence = Instant::now() + SILENCE;
    let until = until.map_or(silence, |until| until.min(silence));
    loop {
        if hung_up.load(Ordering::Relaxed) {
            return Err(End::Closed);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(End::Late);
        }
        match stream.set_read_timeout(Some(left.clamp(Duration::from_millis(1), LOOK))) {
            // So says macOS once both ends have said their last word. What came before can still be read, and nothing waits.
            Err(error) if error.kind() == ErrorKind::InvalidInput => {}
            set => set.map_err(broken)?,
        }
        // Only looked at while it waits: on Windows something can be lost when the time for reading is over.
        let count = match stream.peek(&mut [0]) {
            Ok(0) => return Err(End::Closed),
            Ok(_) => stream.read(out),
            Err(error) => Err(error),
        };
        match count {
            Ok(0) => return Err(End::Closed),
            Ok(count) => return Ok(count),
            Err(error) if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(error) => return Err(broken(error)),
        }
    }
}

fn read_fully(stream: &TcpStream, out: &mut [u8], until: Option<Instant>, hung_up: &AtomicBool) -> Result<(), End> {
    let mut filled = 0;
    while filled < out.len() {
        filled += read_some(stream, &mut out[filled..], until, hung_up)?;
    }
    Ok(())
}

/// The half of a connection that listens.
pub struct Ears {
    stream: TcpStream,
    pub lock: Lock,
    /// The number of the next message.
    pub next: u64,
    until: Option<Instant>,
    hung_up: HungUp,
    heard: Vec<u8>,
    at: usize,
}

impl Ears {
    /// All that comes from now on has to come before this time, or only without long silence.
    pub fn until(&mut self, until: Option<Instant>) {
        self.until = until;
    }

    /// The next message.
    pub fn hear(&mut self) -> Result<(u8, Vec<u8>), End> {
        let mut head = [0; HEAD];
        read_fully(&self.stream, &mut head, self.until, &self.hung_up)?;
        let mut sealed = vec![0; length_of(&head)];
        read_fully(&self.stream, &mut sealed, self.until, &self.hung_up)?;
        let mut what = vec![0; sealed.len()];
        let count = self.lock.read_message_with_additional_data(self.next, &[head[0]], &sealed, &mut what).map_err(|_| End::Nonsense)?;
        self.next += 1;
        what.truncate(count);
        Ok((head[0], what))
    }

    /// Fills `out` from the messages with bytes.
    pub fn take(&mut self, out: &mut [u8]) -> Result<(), End> {
        self.take_while(out, &|| true)
    }

    /// The same, for something that the other end needs time for. It says `TICK` meanwhile, and then this can end too.
    pub fn take_while(&mut self, out: &mut [u8], goes_on: &dyn Fn() -> bool) -> Result<(), End> {
        let mut filled = 0;
        while filled < out.len() {
            if self.at == self.heard.len() {
                let (kind, what) = self.hear()?;
                match kind {
                    BYTES => (self.heard, self.at) = (what, 0),
                    TICK if goes_on() => {}
                    TICK => return Err(End::Cancelled),
                    _ => return Err(end_by(kind, &what)),
                }
                continue;
            }
            let count = (out.len() - filled).min(self.heard.len() - self.at);
            out[filled..filled + count].copy_from_slice(&self.heard[self.at..self.at + count]);
            filled += count;
            self.at += count;
        }
        Ok(())
    }

    /// So many bytes. The memory for them grows with what comes, and not with what is promised.
    pub fn take_long(&mut self, length: usize, goes_on: &dyn Fn() -> bool) -> Result<Vec<u8>, End> {
        let mut out = Vec::new();
        while out.len() < length {
            let at = out.len();
            out.resize((at + (1 << 18)).min(length), 0);
            self.take_while(&mut out[at..], goes_on)?;
        }
        Ok(out)
    }

    /// Nothing is left of the last message.
    pub fn is_empty(&self) -> bool {
        self.at == self.heard.len()
    }
}

/// The half that speaks.
pub struct Mouth {
    stream: TcpStream,
    pub lock: Lock,
    pub next: u64,
}

impl Mouth {
    pub fn say(&mut self, kind: u8, what: &[u8]) -> Result<(), End> {
        let mut rest = what;
        loop {
            let (now, later) = rest.split_at(rest.len().min(16 * MOST));
            let (sealed, count) = seal(&self.lock, self.next, kind, now)?;
            self.next += count;
            self.stream.write_all(&sealed).map_err(broken)?;
            rest = later;
            if rest.is_empty() {
                return Ok(());
            }
        }
    }
}

// ── The beginning ──────────────────────────────────────────────────────────

/// A connection that is ready.
pub struct Link {
    pub stream: TcpStream,
    pub hung_up: HungUp,
    pub ears: Ears,
    pub mouth: Mouth,
    /// Of the other computer.
    pub key: Key,
    /// Six digits, the same on both ends.
    pub code: String,
    /// What both ends speak.
    pub version: u8,
}

/// Begins a connection that this computer made.
pub fn call(stream: TcpStream, own: &Keys, version: u8, until: Instant) -> Result<Link, End> {
    begin(stream, own, version, true, until)
}

/// Begins one that another computer made.
pub fn answer(stream: TcpStream, own: &Keys, version: u8, until: Instant) -> Result<Link, End> {
    begin(stream, own, version, false, until)
}

fn begin(stream: TcpStream, own: &Keys, version: u8, is_first: bool, until: Instant) -> Result<Link, End> {
    let (mut link, handshake) = shake_hands(stream, own, version, is_first, until)?;
    link.code = agree(&mut link.ears, &mut link.mouth, &handshake, is_first)?;
    Ok(link)
}

/// Gives the connection without its code, and the checksum of the handshake, which is the same on both ends and nowhere else.
fn shake_hands(stream: TcpStream, own: &Keys, version: u8, is_first: bool, until: Instant) -> Result<(Link, Vec<u8>), End> {
    let wrong = |_: snow::Error| End::Nonsense;
    stream.set_nodelay(true).map_err(broken)?;
    stream.set_write_timeout(Some(STUCK)).map_err(broken)?;
    let params: NoiseParams = PATTERN.parse().map_err(wrong)?;
    let builder = Builder::new(params).local_private_key(own.secret()).map_err(wrong)?.prologue(PROLOGUE).map_err(wrong)?;
    let built = if is_first { builder.build_initiator() } else { builder.build_responder() };
    let mut hands = built.map_err(wrong)?;
    // None of the three messages is longer.
    let (mut message, mut said) = ([0u8; 256], [0u8; 256]);
    // The first version said nothing of itself.
    let own_word: &[u8] = if version > 1 { &[version] } else { &[] };
    let (mut theirs, mut is_sealed) = (1, false);
    let hung_up = HungUp::default();
    while !hands.is_handshake_finished() {
        if hands.is_my_turn() {
            // The first message of the three is not sealed yet.
            let word = if is_sealed { own_word } else { &[] };
            let length = hands.write_message(word, &mut message).map_err(wrong)?;
            let mut out = (length as u16).to_le_bytes().to_vec();
            out.extend_from_slice(&message[..length]);
            (&stream).write_all(&out).map_err(broken)?;
        } else {
            let mut length = [0; 2];
            read_fully(&stream, &mut length, Some(until), &hung_up)?;
            let part = message.get_mut(..usize::from(u16::from_le_bytes(length))).ok_or(End::Nonsense)?;
            read_fully(&stream, part, Some(until), &hung_up)?;
            let length = hands.read_message(part, &mut said).map_err(wrong)?;
            if let Some(word) = said[..length].first().filter(|_| is_sealed) {
                theirs = *word;
            }
        }
        is_sealed = true;
    }
    let handshake = hands.get_handshake_hash().to_vec();
    let key: Key = hands.get_remote_static().and_then(|key| key.try_into().ok()).ok_or(End::Nonsense)?;
    let lock: Lock = Arc::new(hands.into_stateless_transport_mode().map_err(wrong)?);
    let own_stream = || stream.try_clone().map_err(broken);
    let ears =
        Ears { stream: own_stream()?, lock: lock.clone(), next: 0, until: Some(until), hung_up: hung_up.clone(), heard: Vec::new(), at: 0 };
    let mouth = Mouth { stream: own_stream()?, lock, next: 0 };
    // On Windows each of them has its own times.
    mouth.stream.set_write_timeout(Some(STUCK)).map_err(broken)?;
    Ok((Link { stream, hung_up, ears, mouth, key, code: String::new(), version: theirs.clamp(1, version) }, handshake))
}

/// Draws the two numbers, and gives the code.
fn agree(ears: &mut Ears, mouth: &mut Mouth, handshake: &[u8], is_first: bool) -> Result<String, End> {
    let own: [u8; 32] = random().map_err(|words| End::own(words, Reason::Other))?;
    let mut theirs = [0; 32];
    if is_first {
        mouth.say(BYTES, &promise(handshake, &own))?;
        ears.take(&mut theirs)?;
        mouth.say(BYTES, &own)?;
        return Ok(code_of(handshake, &own, &theirs));
    }
    let mut promised = [0; 32];
    ears.take(&mut promised)?;
    mouth.say(BYTES, &own)?;
    ears.take(&mut theirs)?;
    if promise(handshake, &theirs) != promised {
        return Err(End::Nonsense);
    }
    Ok(code_of(handshake, &theirs, &own))
}

fn promise(handshake: &[u8], number: &[u8; 32]) -> [u8; 32] {
    checksum(&[b"UniView Nearby promise", handshake, number])
}

fn code_of(handshake: &[u8], first: &[u8; 32], second: &[u8; 32]) -> String {
    let sum = checksum(&[b"UniView Nearby code", handshake, first, second]);
    let number = sum[..8].iter().fold(0u64, |number, byte| number << 8 | u64::from(*byte));
    format!("{:06}", number % 1_000_000)
}

/// Waits until the other end says something, or until `goes_on` says no: then false.
pub fn wait(stream: &TcpStream, until: Instant, mut goes_on: impl FnMut() -> bool) -> Result<bool, End> {
    stream.set_nonblocking(true).map_err(broken)?;
    let result = loop {
        if !goes_on() {
            break Ok(false);
        }
        match stream.peek(&mut [0]) {
            Ok(0) => break Err(End::Closed),
            Ok(_) => break Ok(true),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => break Err(End::Closed),
        }
        if Instant::now() >= until {
            break Err(End::Late);
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    stream.set_nonblocking(false).map_err(broken)?;
    result
}

/// Hangs up after the last word, in a way that the other end still hears it.
pub fn hang_up(stream: &TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    drain(stream);
}

/// Reads what still comes, for a moment. A connection that is closed with something unread takes the last words along.
pub fn drain(mut stream: &TcpStream) {
    let until = Instant::now() + Duration::from_secs(3);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut nowhere = vec![0; 1 << 16];
    while Instant::now() < until && matches!(stream.read(&mut nowhere), Ok(count) if count > 0) {}
}

#[cfg(test)]
pub mod tests {
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    pub fn keys() -> Keys {
        Keys::of(random().unwrap()).unwrap()
    }

    /// The two ends of a connection that stays in this computer.
    fn two_ends() -> (TcpStream, TcpStream) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let first = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        (first, door.accept().unwrap().0)
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(20)
    }

    fn linked(a: &Keys, b: &Keys) -> (Link, Link) {
        let (first, second) = two_ends();
        thread::scope(|scope| {
            let called = scope.spawn(|| call(first, a, VERSION, soon()).unwrap());
            let answered = answer(second, b, VERSION, soon()).unwrap();
            (called.join().unwrap(), answered)
        })
    }

    #[test]
    fn both_know_each_other_and_show_one_code() {
        let (a, b) = (keys(), keys());
        let (mut first, mut second) = linked(&a, &b);
        assert_eq!((first.key, second.key), (b.public, a.public));
        assert_eq!(first.code, second.code);
        assert!(first.code.len() == 6 && first.code.bytes().all(|digit| digit.is_ascii_digit()));
        let long: Vec<u8> = (0..200_000u32).map(|number| number as u8).collect();
        first.mouth.say(BYTES, &long).unwrap();
        first.mouth.say(CANCEL, &[]).unwrap();
        let mut heard = vec![0; long.len()];
        second.ears.take(&mut heard).unwrap();
        assert!(heard == long && second.ears.is_empty());
        assert_eq!(second.ears.take(&mut [0]), Err(End::Withdrawn));
        second.mouth.say(PROBLEM, &[Reason::Room.byte()]).unwrap();
        assert_eq!(first.ears.take(&mut [0]), Err(End::Told(Reason::Room)));
    }

    #[test]
    fn both_speak_what_the_older_one_speaks() {
        let (a, b) = (keys(), keys());
        for (one, other, both) in [(1, 1, 1), (1, 2, 1), (2, 1, 1), (2, 2, 2), (2, 9, 2)] {
            let (first, second) = two_ends();
            thread::scope(|scope| {
                let called = scope.spawn(|| call(first, &a, one, soon()).unwrap());
                let answered = answer(second, &b, other, soon()).unwrap();
                assert_eq!((called.join().unwrap().version, answered.version), (both, both), "{one} and {other}");
            });
        }
    }

    #[test]
    fn compares_secrets() {
        let one: Secret = random().unwrap();
        assert!(is_same(&one, &one.clone()));
        for at in [0, 15, 31] {
            let mut other = one;
            other[at] ^= 1;
            assert!(!is_same(&one, &other));
        }
    }

    /// The one between them has to shake hands twice, and the codes show it. Once in a million they are the same by chance.
    #[test]
    fn someone_between_them_makes_two_codes() {
        let (a, b, between) = (keys(), keys(), keys());
        let codes: Vec<String> = (0..2)
            .map(|_| {
                let (first, _) = linked(&a, &between);
                let (_, second) = linked(&between, &b);
                assert_eq!((first.key, second.key), (between.public, between.public));
                format!("{} {}", first.code, second.code)
            })
            .collect();
        assert!(codes.iter().any(|codes| codes[..6] != codes[7..]), "{codes:?}");
    }

    #[test]
    fn a_number_has_to_be_the_one_that_was_promised() {
        let (a, b) = (keys(), keys());
        let (first, second) = two_ends();
        thread::scope(|scope| {
            let liar = scope.spawn(|| {
                let (mut link, handshake) = shake_hands(first, &a, VERSION, true, soon()).unwrap();
                link.mouth.say(BYTES, &promise(&handshake, &[1; 32])).unwrap();
                link.ears.take(&mut [0; 32]).unwrap();
                link.mouth.say(BYTES, &[2; 32]).unwrap();
                link
            });
            assert_eq!(answer(second, &b, VERSION, soon()).err(), Some(End::Nonsense));
            liar.join().unwrap();
        });
    }

    #[test]
    fn opens_only_what_was_sealed_and_in_its_order() {
        let (first, second) = linked(&keys(), &keys());
        let long: Vec<u8> = (0..3 * MOST + 5).map(|number| (number / 7) as u8).collect();
        let (sealed, count) = seal(&first.mouth.lock, 10, BYTES, &long).unwrap();
        assert_eq!((count, whole_in(&sealed)), (4, (sealed.len(), 4)));
        assert_eq!(whole_in(&sealed[..sealed.len() - 1]), (3 * WHOLE, 3));
        assert_eq!(open(&second.ears.lock, 10, &sealed), (long.clone(), None));
        assert_eq!(open(&second.ears.lock, 11, &sealed), (Vec::new(), Some(End::Nonsense)));
        // One bit in the second message, in the seal, in its kind, in its length.
        for at in [WHOLE + 100, 2 * WHOLE - 1, WHOLE, WHOLE + 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            let (bytes, end) = open(&second.ears.lock, 10, &changed);
            assert!(bytes == long[..MOST] && end == Some(End::Nonsense), "{at}");
        }
        // Its own end cannot open it: each way has a key of its own.
        assert_eq!(open(&first.ears.lock, 10, &sealed).1, Some(End::Nonsense));
        assert_eq!(whole_in(&[]), (0, 0));
    }

    #[test]
    fn says_why_it_ends() {
        let (first, second) = linked(&keys(), &keys());
        let (mut sealed, count) = seal(&first.mouth.lock, 0, BYTES, b"abc").unwrap();
        sealed.extend(seal(&first.mouth.lock, count, TICK, &[]).unwrap().0);
        sealed.extend(seal(&first.mouth.lock, count + 1, PROBLEM, &[Reason::Source.byte()]).unwrap().0);
        assert_eq!(open(&second.ears.lock, 0, &sealed), (b"abc".to_vec(), Some(End::Told(Reason::Source))));
    }

    #[test]
    fn nonsense_and_silence_end_it() {
        let own = keys();
        let (mut first, second) = two_ends();
        first.write_all(&[255; 600]).unwrap();
        assert_eq!(answer(second, &own, VERSION, soon()).err(), Some(End::Nonsense));
        let (_first, second) = two_ends();
        assert_eq!(answer(second, &own, VERSION, Instant::now() + Duration::from_millis(80)).err(), Some(End::Late));
        let (first, second) = two_ends();
        drop(first);
        assert_eq!(answer(second, &own, VERSION, soon()).err(), Some(End::Closed));
    }

    #[test]
    fn waits_for_a_word_or_for_its_end() {
        let (mut first, second) = two_ends();
        assert_eq!(wait(&second, soon(), || false), Ok(false));
        assert_eq!(wait(&second, Instant::now(), || true), Err(End::Late));
        first.write_all(&[1]).unwrap();
        assert_eq!(wait(&second, soon(), || true), Ok(true));
        let mut one = [0];
        read_fully(&second, &mut one, None, &AtomicBool::new(false)).unwrap();
        drop(first);
        assert_eq!(wait(&second, soon(), || true), Err(End::Closed));
    }

    #[test]
    fn nobody_waits_on_after_hanging_up() {
        let (mut first, second) = two_ends();
        let hung_up = AtomicBool::new(false);
        first.write_all(b"abc").unwrap();
        let mut out = [0; 2];
        assert_eq!(read_some(&second, &mut out, None, &hung_up), Ok(2));
        assert_eq!((read_some(&second, &mut out, None, &hung_up), out), (Ok(1), *b"cb"));
        let began = Instant::now();
        assert_eq!(read_some(&second, &mut out, Some(began + Duration::from_millis(50)), &hung_up), Err(End::Late));
        thread::scope(|scope| {
            let waiting = scope.spawn(|| read_some(&second, &mut [0; 9], None, &hung_up));
            thread::sleep(Duration::from_millis(50));
            hung_up.store(true, Ordering::Relaxed);
            assert_eq!(waiting.join().unwrap(), Err(End::Closed));
        });
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_checksum_does_not_depend_on_the_blocks() {
        let content: Vec<u8> = (0..5 * LEAF + 3).map(|number| (number / 3) as u8).collect();
        let mut sum = Sum::new();
        content.chunks(2 * LEAF).for_each(|block| sum.add(block));
        assert_eq!(sum.end(), sum_of(&content));
        assert_ne!(sum_of(&content), sum_of(&content[1..]));
        assert_ne!(sum_of(&[]), sum_of(&[0]));
    }
}

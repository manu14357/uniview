//! How computers on the same network find each other: each says now and then that it is there, to a group address that
//! no router passes on. Anyone on the network can hear it and can say such a thing, so it is only a hint where to call.
//! Who really answers there, its key shows.

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockRef, Socket, Type};

use super::bytes::{shown, Bytes};
use super::secure::Key;

/// In the range that is kept for groups inside of an organization.
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 85, 86);
const PORT: u16 = 48_533;
pub const EVERY: Duration = Duration::from_secs(3);
/// Questions are answered no more often than this, whoever asks.
const REST: Duration = Duration::from_millis(200);

const MARK: &[u8; 4] = b"UVNB";
const VERSION: u8 = 1;
pub const LONGEST_NAME: usize = 40;

pub type Id = [u8; 8];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Word {
    Here,
    /// It is new and wants to know who else is there.
    Who,
    Bye,
}

/// All that a computer says of itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Announcement {
    pub word: Word,
    /// Random, and another one each time the app starts.
    pub id: Id,
    pub key: Key,
    /// Where it can be called.
    pub port: u16,
    pub name: String,
}

impl Announcement {
    pub fn pack(&self) -> Vec<u8> {
        let name: String = self.name.chars().take(LONGEST_NAME).collect();
        let mut out = MARK.to_vec();
        out.push(VERSION);
        out.push(match self.word {
            Word::Here => 0,
            Word::Who => 1,
            Word::Bye => 2,
        });
        out.extend_from_slice(&self.id);
        out.extend_from_slice(&self.key);
        out.extend_from_slice(&self.port.to_le_bytes());
        // 40 letters have at most 160 bytes.
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out
    }

    /// `None` for anything that is not exactly such an announcement.
    pub fn unpack(bytes: &[u8]) -> Option<Announcement> {
        let mut rest = Bytes(bytes);
        if rest.take(MARK.len())? != MARK || rest.byte()? != VERSION {
            return None;
        }
        let word = match rest.byte()? {
            0 => Word::Here,
            1 => Word::Who,
            2 => Word::Bye,
            _ => return None,
        };
        let (id, key, port) = (rest.array()?, rest.array()?, rest.u16()?);
        let length = usize::from(rest.byte()?);
        let name = shown(rest.text(length)?, LONGEST_NAME);
        (rest.0.is_empty() && port != 0).then_some(Announcement { word, id, key, port, name })
    }
}

/// Only addresses that are not on the internet.
pub fn is_near(address: Ipv4Addr) -> bool {
    address.is_private() || address.is_link_local()
}

/// Who announces this computer, and keeps the others.
pub trait Host {
    fn says(&self, word: Word) -> Vec<u8>;
    fn hears(&self, announcement: Announcement, from: Ipv4Addr);
    /// Called every few seconds, to forget those that have gone.
    fn looks_around(&self);
}

pub fn open() -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Another user of this computer can have the app open too.
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    let socket: UdpSocket = socket.into();
    // It does not leave this network.
    socket.set_multicast_ttl_v4(1)?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    Ok(socket)
}

/// Says that this computer is there and hears the others, until it is over.
pub fn run(socket: &UdpSocket, is_over: &AtomicBool, has_news: &AtomicBool, host: &dyn Host) {
    let mut networks = BTreeSet::new();
    let mut next = Instant::now();
    let mut answered: Option<Instant> = None;
    // As long as any packet can be: on Windows one that does not fit is an error.
    let mut buffer = vec![0; 1 << 16];
    while !is_over.load(Ordering::Relaxed) {
        if Instant::now() >= next || has_news.swap(false, Ordering::Relaxed) {
            // Networks come and go while the app runs.
            let is_new = join(socket, &mut networks);
            shout(socket, &networks, &host.says(if is_new { Word::Who } else { Word::Here }));
            host.looks_around();
            next = Instant::now() + EVERY;
        }
        let (count, from) = match socket.recv_from(&mut buffer) {
            Ok(heard) => heard,
            Err(error) if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => continue,
            // For example when an answer did not arrive, or while no network is there.
            Err(_) => {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        let IpAddr::V4(address) = from.ip() else { continue };
        let Some(announcement) = Announcement::unpack(&buffer[..count]).filter(|_| is_near(address)) else { continue };
        let is_question = announcement.word == Word::Who;
        host.hears(announcement, address);
        // Only to the port of other UniViews: an answer cannot be sent to something else by way of this.
        if is_question && from.port() == PORT && answered.is_none_or(|at| at.elapsed() >= REST) {
            answered = Some(Instant::now());
            let _ = socket.send_to(&host.says(Word::Here), from);
        }
    }
    shout(socket, &networks, &host.says(Word::Bye));
}

/// Joins the group on all networks that this computer is in now. True if one of them is new.
fn join(socket: &UdpSocket, networks: &mut BTreeSet<Ipv4Addr>) -> bool {
    let now: BTreeSet<Ipv4Addr> = own_addresses().into_iter().filter(|address| is_near(*address)).collect();
    networks.retain(|old| {
        let is_there = now.contains(old);
        if !is_there {
            let _ = socket.leave_multicast_v4(&GROUP, old);
        }
        is_there
    });
    let before = networks.len();
    for new in now {
        if !networks.contains(&new) && socket.join_multicast_v4(&GROUP, &new).is_ok() {
            networks.insert(new);
        }
    }
    networks.len() > before
}

fn shout(socket: &UdpSocket, networks: &BTreeSet<Ipv4Addr>, what: &[u8]) {
    for own in networks {
        if SockRef::from(socket).set_multicast_if_v4(own).is_ok() {
            let _ = socket.send_to(what, SocketAddrV4::new(GROUP, PORT));
        }
    }
}

/// The addresses of this computer in the networks that it is connected to.
#[cfg(windows)]
fn own_addresses() -> Vec<Ipv4Addr> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const FLAGS: u32 = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut found = Vec::new();
    let mut size = 16_u32 << 10;
    // The list can grow between two calls.
    for _ in 0..4 {
        // In eights, as the structures in it need it.
        let mut memory = vec![0u64; (size as usize).div_ceil(8)];
        let first = memory.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        match unsafe { GetAdaptersAddresses(u32::from(AF_INET), FLAGS, std::ptr::null(), first, &mut size) } {
            ERROR_SUCCESS => {}
            ERROR_BUFFER_OVERFLOW => continue,
            // Also when there is no network at all.
            _ => return found,
        }
        let mut adapter = first.cast_const();
        // Everything that is pointed to is in `memory`, or null at the end of a list.
        while let Some(about) = unsafe { adapter.as_ref() } {
            let mut address = about.FirstUnicastAddress.cast_const();
            while let Some(one) = unsafe { address.as_ref() } {
                let place = one.Address.lpSockaddr.cast_const().cast::<SOCKADDR_IN>();
                let is_whole = one.Address.iSockaddrLength as usize >= std::mem::size_of::<SOCKADDR_IN>();
                if about.OperStatus == IfOperStatusUp && is_whole && !place.is_null() {
                    let place = unsafe { place.read_unaligned() };
                    if place.sin_family == AF_INET {
                        found.push(Ipv4Addr::from(unsafe { place.sin_addr.S_un.S_addr }.to_ne_bytes()));
                    }
                }
                address = one.Next.cast_const();
            }
            adapter = about.Next.cast_const();
        }
        return found;
    }
    found
}

#[cfg(target_os = "macos")]
fn own_addresses() -> Vec<Ipv4Addr> {
    const WANTED: libc::c_int = libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_MULTICAST;
    let mut found = Vec::new();
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut first) } != 0 {
        return found;
    }
    let mut next = first.cast_const();
    while let Some(one) = unsafe { next.as_ref() } {
        next = one.ifa_next.cast_const();
        if one.ifa_flags as libc::c_int & WANTED != WANTED || one.ifa_addr.is_null() {
            continue;
        }
        if i32::from(unsafe { (*one.ifa_addr).sa_family }) == libc::AF_INET {
            let place = unsafe { one.ifa_addr.cast::<libc::sockaddr_in>().read_unaligned() };
            found.push(Ipv4Addr::from(place.sin_addr.s_addr.to_ne_bytes()));
        }
    }
    unsafe { libc::freeifaddrs(first) };
    found
}

#[cfg(not(any(windows, target_os = "macos")))]
fn own_addresses() -> Vec<Ipv4Addr> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcement() -> Announcement {
        Announcement { word: Word::Who, id: [7; 8], key: [9; 32], port: 50_123, name: "Anna’s PC".into() }
    }

    #[test]
    fn an_announcement_comes_out_as_it_went_in() {
        for word in [Word::Here, Word::Who, Word::Bye] {
            let said = Announcement { word, ..announcement() };
            assert_eq!(Announcement::unpack(&said.pack()), Some(said));
        }
        let long = Announcement { name: "ü".repeat(300), ..announcement() };
        assert_eq!(Announcement::unpack(&long.pack()).unwrap().name, "ü".repeat(LONGEST_NAME));
        // Nobody makes a name that turns the words around it.
        let strange = Announcement { name: "a\u{202e}b\n".into(), ..announcement() };
        assert_eq!(Announcement::unpack(&strange.pack()).unwrap().name, "ab");
    }

    #[test]
    fn anything_else_is_none() {
        let good = announcement().pack();
        assert!((0..good.len()).all(|end| Announcement::unpack(&good[..end]).is_none()));
        let mut longer = good.clone();
        longer.push(0);
        assert!(Announcement::unpack(&longer).is_none());
        let changed = |at: usize, byte: u8| {
            let mut bytes = good.clone();
            bytes[at] = byte;
            Announcement::unpack(&bytes)
        };
        // The mark, the version, the word, and letters that are none.
        assert!(changed(0, 0).is_none() && changed(4, 2).is_none() && changed(5, 3).is_none() && changed(49, 0xff).is_none());
        assert!(Announcement::unpack(&Announcement { port: 0, ..announcement() }.pack()).is_none());
        assert!(Announcement::unpack(&[255; 2000]).is_none() && Announcement::unpack(&[]).is_none());
    }

    #[test]
    fn only_near_addresses_count() {
        for near in ["192.168.1.7", "10.0.0.1", "172.16.9.9", "169.254.3.4"] {
            assert!(is_near(near.parse().unwrap()), "{near}");
        }
        for far in ["8.8.8.8", "172.32.0.1", "127.0.0.1", "0.0.0.0", "239.255.85.86", "192.169.1.1"] {
            assert!(!is_near(far.parse().unwrap()), "{far}");
        }
    }

    #[test]
    fn asks_the_system_for_its_addresses() {
        // There may be none. It only has to answer.
        assert!(own_addresses().iter().all(|address| !address.is_unspecified()));
    }
}

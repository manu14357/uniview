//! Files on an FTP server. Each connection can only do one thing at a time, so a few are kept for each server.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustls::ClientConfig;
use suppaftp::types::{FileType, Response};
use suppaftp::{Encoding, FtpError, FtpResult, Mode, RustlsConnector, RustlsFtpStream, Status, TlsConnector, TransferStream};

use super::address::NOBODY;
use super::certificate::{self, Check};
use super::lists;
use super::place::{Answer, Pieces, Place, Trouble};
use super::store::Server;
use crate::item::{Item, FOLDER, LINK};

/// So long a server may take to answer at all.
const CONNECT: Duration = Duration::from_secs(10);
/// And so long it may be silent in the middle of something.
const SILENCE: Duration = Duration::from_secs(30);
/// What was broken off is not waited for.
const HURRY: Duration = Duration::from_millis(300);
/// Many servers allow no more from one computer.
const MOST_LINES: usize = 3;
/// A connection that nobody needs is closed after this time.
const LONGEST_IDLE: Duration = Duration::from_secs(120);
/// After this time it is asked whether it is still there.
const FRESH: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(15) };
const ALIVE: Duration = Duration::from_secs(4);
/// Bytes at a time.
const STEP: usize = 1 << 17;
/// A list of more bytes than these is not read to its end.
const LONGEST_LIST: u64 = 256 << 20;
/// Of so many links in a folder it is found out whether they lead to folders.
const MOST_LINKS: usize = 20;

/// The connection for a file or a list.
type Data = TransferStream<<RustlsConnector as TlsConnector>::Stream>;

/// Names of files are sent as they came. Old servers do not write them in UTF-8.
#[derive(Debug, Clone, Default)]
struct Names {
    is_old: Arc<AtomicBool>,
}

impl Names {
    fn is_old(&self) -> bool {
        self.is_old.load(Ordering::Relaxed)
    }
}

impl Encoding for Names {
    fn decode(&self, bytes: &[u8]) -> String {
        if self.is_old() {
            bytes.iter().map(|byte| char::from(*byte)).collect()
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        }
    }

    fn encode(&self, text: &str) -> io::Result<Vec<u8>> {
        if !self.is_old() {
            return Ok(text.as_bytes().to_vec());
        }
        let strange = || io::Error::new(ErrorKind::InvalidInput, "This old server does not know all letters of the name. Use plain letters.");
        text.chars().map(|letter| u8::try_from(u32::from(letter)).map_err(|_| strange())).collect()
    }
}

/// A connection that is logged in, and what its server can do.
struct Line {
    ftp: RustlsFtpStream,
    has_standard_list: bool,
    knows_utf8: bool,
    sets_times: bool,
}

#[derive(Default)]
struct Lines {
    idle: Vec<(Line, Instant)>,
    /// Those in use.
    out: usize,
    is_closed: bool,
}

#[derive(Default)]
struct Pool {
    lines: Mutex<Lines>,
    returned: Condvar,
}

impl Pool {
    fn held(&self) -> MutexGuard<'_, Lines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A connection in use. It goes back when it is let go in good order, and is closed otherwise.
struct Lease {
    line: Option<Line>,
    pool: Arc<Pool>,
    is_good: bool,
    /// It was used before: the server may have closed it in the meantime.
    is_used: bool,
}

impl Lease {
    fn line(&mut self) -> Answer<&mut Line> {
        self.line.as_mut().ok_or_else(|| Trouble::Broken("The connection to the server is gone.".into()))
    }

    /// Closes what is in the middle of something without waiting for the server.
    fn breaks_off(&mut self, data: Option<Data>) {
        self.is_good = false;
        if let Some(line) = &self.line {
            let _ = line.ftp.get_ref().set_read_timeout(Some(HURRY));
        }
        if let Some(data) = &data {
            let _ = data.get_ref().get_ref().shutdown(std::net::Shutdown::Both);
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let line = self.line.take();
        let mut lines = self.pool.held();
        lines.out = lines.out.saturating_sub(1);
        let closed = match line {
            Some(line) if self.is_good && !lines.is_closed => {
                lines.idle.push((line, Instant::now()));
                None
            }
            line => line,
        };
        drop(lines);
        self.pool.returned.notify_one();
        drop(closed);
    }
}

pub struct Ftp {
    server: Server,
    password: String,
    pool: Arc<Pool>,
    names: Names,
    /// How to encrypt, made for the first connection: the further ones go on with what it agreed on.
    secrets: Mutex<Option<(Arc<ClientConfig>, Arc<Check>)>>,
    wants_newest: AtomicBool,
}

fn path_of(pieces: Pieces) -> String {
    format!("/{}", pieces.join("/"))
}

/// What the server says itself.
fn said(response: &Response) -> String {
    let text = String::from_utf8_lossy(&response.body);
    let last = text.lines().rfind(|line| !line.trim().is_empty()).unwrap_or_default().trim();
    let last = last.get(4..).filter(|_| last.get(..3).is_some_and(|code| code.bytes().all(|byte| byte.is_ascii_digit()))).unwrap_or(last);
    last.chars().filter(|letter| !letter.is_control()).take(200).collect()
}

fn of_network(error: &io::Error) -> Trouble {
    Trouble::Broken(match error.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "The server does not answer.".into(),
        ErrorKind::ConnectionRefused => "There is no FTP server at this address and port.".into(),
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof | ErrorKind::NotConnected => "The connection to the server broke off.".into(),
        ErrorKind::InvalidInput => return Trouble::Words(error.to_string()),
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown => "The server cannot be reached. Is this computer online?".into(),
        _ => format!("The connection to the server broke off: {error}"),
    })
}

fn trouble(error: FtpError) -> Trouble {
    match error {
        FtpError::ConnectionError(error) => of_network(&error),
        FtpError::SecureError(reason) => Trouble::Words(format!("The connection could not be encrypted: {reason}")),
        FtpError::UnexpectedResponse(response) => {
            let said = said(&response);
            match response.status {
                Status::NotAvailable | Status::CannotOpenDataConnection | Status::TransferAborted => Trouble::Broken(format!("The server broke off: {said}")),
                Status::NotLoggedIn | Status::InvalidCredentials => Trouble::Password(format!("The server does not let you in: {said}")),
                Status::ExceededStorage | Status::RequestedActionNotTaken => Trouble::Words(format!("There is no room for it on the server: {said}")),
                _ => Trouble::Words(format!("The server says: {said}")),
            }
        }
        FtpError::BadResponse => Trouble::Broken("The server gave an answer that UniView does not understand.".into()),
        FtpError::InvalidAddress(_) => Trouble::words("The server gave a strange address for the file."),
        FtpError::DataConnectionAlreadyOpen => Trouble::Broken("The connection is still busy.".into()),
    }
}

fn is_status(error: &FtpError, wanted: &[Status]) -> bool {
    matches!(error, FtpError::UnexpectedResponse(response) if wanted.contains(&response.status))
}

/// The server does not know this command.
const UNKNOWN: [Status; 4] = [Status::BadCommand, Status::BadArguments, Status::NotImplemented, Status::NotImplementedParameter];

fn dial(address: &SocketAddr) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(address, CONNECT)?;
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(SILENCE))?;
    let _ = stream.set_nodelay(true);
    // While a large file goes over the other connection, a router may forget this one.
    let _ = socket2::SockRef::from(&stream).set_tcp_keepalive(&socket2::TcpKeepalive::new().with_time(Duration::from_secs(30)));
    Ok(stream)
}

/// Whether an older connection is still good. A network that went away says nothing, which is not waited for long.
fn is_alive(line: &mut Line) -> bool {
    let waits = |line: &Line, time: Duration| line.ftp.get_ref().set_read_timeout(Some(time)).is_ok();
    waits(line, ALIVE) && line.ftp.noop().is_ok() && waits(line, SILENCE)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

impl Ftp {
    pub fn new(server: Server, password: String) -> Ftp {
        Ftp { server, password, pool: Arc::default(), names: Names::default(), secrets: Mutex::new(None), wants_newest: AtomicBool::new(false) }
    }

    /// No further connection is kept. Those in use are closed when they are done.
    pub fn close(&self) {
        let mut lines = self.pool.held();
        lines.is_closed = true;
        let idle = std::mem::take(&mut lines.idle);
        drop(lines);
        drop(idle);
    }

    /// The folder that the server begins with for this user.
    pub fn first_folder(&self) -> Answer<String> {
        self.with(true, |line| line.ftp.pwd().map_err(trouble))
    }

    // ── Connections ────────────────────────────────────────────────────────

    fn secrets(&self) -> Answer<(Arc<ClientConfig>, Arc<Check>)> {
        let mut secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = &*secrets {
            return Ok(known.clone());
        }
        let made = certificate::config(self.server.fingerprint.clone(), self.wants_newest.load(Ordering::Relaxed))
            .map_err(|error| Trouble::Words(format!("This computer cannot encrypt the connection: {error}")))?;
        Ok(secrets.insert(made).clone())
    }

    fn connect(&self) -> Answer<Line> {
        let addresses = (self.server.host.as_str(), self.server.port).to_socket_addrs();
        let addresses: Vec<SocketAddr> = addresses.map(Iterator::collect).unwrap_or_default();
        let mut last = Trouble::Broken(format!("No server named “{}” was found. Is the address right, and is this computer online?", self.server.host));
        for address in addresses.iter().take(4) {
            match dial(address) {
                Ok(stream) => return self.log_in(stream, address),
                Err(error) => last = of_network(&error),
            }
        }
        Err(last)
    }

    fn greet(&self, stream: TcpStream, address: &SocketAddr) -> Answer<RustlsFtpStream> {
        let mut ftp = RustlsFtpStream::connect_with_stream(stream).map_err(trouble)?;
        ftp.set_encoding(self.names.clone());
        ftp.set_mode(if address.is_ipv6() { Mode::ExtendedPassive } else { Mode::Passive });
        // A server behind a router often names an address that only it knows. Files always come from where it was called.
        ftp.set_passive_nat_workaround(true);
        Ok(ftp.passive_stream_builder(|address| dial(&address).map_err(FtpError::ConnectionError)))
    }

    fn log_in(&self, stream: TcpStream, address: &SocketAddr) -> Answer<Line> {
        let mut ftp = self.greet(stream, address)?;
        if self.server.is_encrypted {
            ftp = match self.encrypt(ftp) {
                // Once more in the newer way, which needs a new connection.
                Err(None) => {
                    let again = dial(address).map_err(|error| of_network(&error))?;
                    self.encrypt(self.greet(again, address)?).map_err(|error| error.unwrap_or(Trouble::words("The server encrypts in a way that UniView does not know.")))?
                }
                Err(Some(error)) => return Err(error),
                Ok(ftp) => ftp,
            };
        }
        let (user, password) = if self.server.user.is_empty() { (NOBODY, "guest@uniview") } else { (self.server.user.as_str(), self.password.as_str()) };
        ftp.login(user, password).map_err(|error| match error {
            FtpError::UnexpectedResponse(response) if response.status == Status::LoginNeedAccount => Trouble::words("This server wants an account beside the name, which UniView cannot give."),
            FtpError::UnexpectedResponse(response) if response.status != Status::NotAvailable => Trouble::Password(format!("The server does not let you in: {}", said(&response))),
            error => trouble(error),
        })?;
        // Asked as if nothing were a good answer: then all lines of it come back, whatever the server makes of it.
        let features = match ftp.custom_command("FEAT", &[]) {
            Err(FtpError::UnexpectedResponse(response)) => String::from_utf8_lossy(&response.body).to_ascii_uppercase(),
            Err(error) => return Err(trouble(error)),
            Ok(_) => String::new(),
        };
        let has = |name: &str| features.lines().skip(1).any(|line| line.split_whitespace().next() == Some(name));
        let line = Line { has_standard_list: has("MLST") || has("MLSD"), knows_utf8: has("UTF8"), sets_times: has("MFMT"), ftp };
        let mut line = line;
        if line.knows_utf8 {
            let _ = line.ftp.opts("UTF8", Some("ON"));
        }
        line.ftp.transfer_type(FileType::Binary).map_err(trouble)?;
        Ok(line)
    }

    /// `None` when the server only knows the newer way to encrypt.
    fn encrypt(&self, ftp: RustlsFtpStream) -> Result<RustlsFtpStream, Option<Trouble>> {
        let (config, check) = self.secrets()?;
        ftp.into_secure(RustlsConnector::from(config), &self.server.host).map_err(|error| {
            if let Some(refused) = check.take_refused() {
                return Some(Trouble::Certificate { fingerprint: refused.fingerprint, reason: refused.reason });
            }
            match &error {
                FtpError::UnexpectedResponse(response) if response.status != Status::NotAvailable => return Some(Trouble::NoEncryption),
                FtpError::ConnectionError(cause) => {
                    let cause = cause.get_ref().and_then(|cause| cause.downcast_ref::<rustls::Error>());
                    let is_about_way = matches!(cause, Some(rustls::Error::AlertReceived(_) | rustls::Error::PeerIncompatible(_)));
                    if is_about_way && !self.wants_newest.swap(true, Ordering::Relaxed) {
                        *self.secrets.lock().unwrap_or_else(PoisonError::into_inner) = None;
                        return None;
                    }
                    if let Some(cause) = cause {
                        return Some(Trouble::Words(format!("The connection could not be encrypted: {cause}")));
                    }
                }
                _ => {}
            }
            Some(trouble(error))
        })
    }

    fn lease(&self) -> Answer<Lease> {
        let end = Instant::now() + SILENCE;
        loop {
            let mut lines = self.pool.held();
            if lines.is_closed {
                return Err(Trouble::words("This server was changed or removed in the meantime."));
            }
            if let Some((mut line, since)) = lines.idle.pop() {
                lines.out += 1;
                drop(lines);
                // From here on it is given back in any case.
                let mut lease = Lease { line: None, pool: self.pool.clone(), is_good: true, is_used: true };
                if since.elapsed() < FRESH || is_alive(&mut line) {
                    lease.line = Some(line);
                    return Ok(lease);
                }
                continue;
            }
            if lines.out < MOST_LINES {
                lines.out += 1;
                let has_others = lines.out > 1;
                drop(lines);
                let mut lease = Lease { line: None, pool: self.pool.clone(), is_good: true, is_used: false };
                match self.connect() {
                    Ok(line) => {
                        lease.line = Some(line);
                        close_later(&self.pool);
                        return Ok(lease);
                    }
                    // Some servers allow only one or two: then this waits for one that is in use.
                    Err(Trouble::Password(_) | Trouble::Broken(_)) if has_others && Instant::now() < end => {
                        drop(lease);
                        let lines = self.pool.held();
                        if lines.idle.is_empty() && lines.out > 0 {
                            drop(self.pool.returned.wait_timeout(lines, Duration::from_secs(2)));
                        }
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Trouble::words("All connections to this server are busy. Try again when the copying is done."));
            }
            drop(self.pool.returned.wait_timeout(lines, left));
        }
    }

    /// Does something with a connection. What changes nothing is done once more if an older connection turns out to be dead.
    fn with<T>(&self, can_repeat: bool, work: impl Fn(&mut Line) -> Answer<T>) -> Answer<T> {
        loop {
            let mut lease = self.lease()?;
            let result = work(lease.line()?);
            if matches!(result, Err(Trouble::Broken(_))) {
                lease.breaks_off(None);
                if can_repeat && lease.is_used {
                    // The others are as old.
                    let old = std::mem::take(&mut self.pool.held().idle);
                    drop(old);
                    continue;
                }
            }
            return result;
        }
    }

    // ── Lists ──────────────────────────────────────────────────────────────

    /// All that a server sends for a command.
    fn fetch(line: &mut Line, command: &str) -> Result<Vec<u8>, FtpError> {
        // Without files some answer at once that they are done.
        let open = |line: &mut Line| line.ftp.custom_data_command(command, &[Status::AboutToSend, Status::AlreadyOpen]);
        let (_, mut data) = match open(line) {
            Err(error) if is_status(&error, &[Status::ClosingDataConnection, Status::RequestedFileActionOk]) => return Ok(Vec::new()),
            result => result?,
        };
        let mut bytes = Vec::new();
        let result = (&mut data).take(LONGEST_LIST).read_to_end(&mut bytes);
        let end = data.finish();
        match result {
            // Not every server says goodbye before it closes an encrypted connection.
            Err(error) if error.kind() != ErrorKind::UnexpectedEof => return Err(FtpError::ConnectionError(error)),
            _ => end?,
        }
        Ok(bytes)
    }

    fn list_in(&self, line: &mut Line, folder: &str) -> Answer<Vec<Item>> {
        let into = line.ftp.cwd(folder);
        let into = match into {
            // The path may have come from before the letters of this server were known.
            Err(error) if is_status(&error, &[Status::FileUnavailable]) && !line.knows_utf8 && !self.names.is_old() && !folder.is_ascii() => {
                self.names.is_old.store(true, Ordering::Relaxed);
                line.ftp.cwd(folder).inspect_err(|_| self.names.is_old.store(false, Ordering::Relaxed))
            }
            result => result,
        };
        into.map_err(trouble)?;
        let mut bytes = Vec::new();
        let mut is_standard = line.has_standard_list;
        if is_standard {
            match Ftp::fetch(line, "MLSD") {
                Ok(list) => bytes = list,
                Err(error) if is_status(&error, &UNKNOWN) => {
                    line.has_standard_list = false;
                    is_standard = false;
                }
                Err(error) => return Err(trouble(error)),
            }
        }
        if !is_standard {
            bytes = match Ftp::fetch(line, "LIST") {
                // An empty folder, for some.
                Err(FtpError::UnexpectedResponse(response)) if matches!(response.status, Status::FileUnavailable | Status::RequestFileActionIgnored) && said(&response).to_lowercase().contains("no ") => Vec::new(),
                result => result.map_err(trouble)?,
            };
        }
        if std::str::from_utf8(&bytes).is_err() && !self.names.is_old() {
            self.names.is_old.store(true, Ordering::Relaxed);
        }
        let text = self.names.decode(&bytes);
        let mut items = if is_standard { lists::standard(&text) } else { lists::usual(&text, now()).ok_or_else(|| Trouble::words("UniView does not understand how this server lists its files."))? };
        for link in items.iter_mut().filter(|item| item.flags & LINK != 0).take(MOST_LINKS) {
            if line.ftp.cwd(format!("{}/{}", folder.trim_end_matches('/'), link.name)).is_ok() {
                link.flags |= FOLDER;
                link.size = 0;
            }
        }
        Ok(items)
    }
}

/// The bytes of a file on their way here.
struct Reading {
    data: Option<Data>,
    /// Given back as soon as the file is at its end: others may wait for it.
    lease: Option<Lease>,
}

impl Read for Reading {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(data) = &mut self.data else { return Ok(0) };
        match data.read(buffer) {
            Ok(0) => {}
            // Not every server says goodbye. Whoever reads this knows how long the file is.
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => {}
            result => return result,
        }
        if !buffer.is_empty() {
            if let Some(data) = self.data.take() {
                let end = data.finish();
                if let Some(mut lease) = self.lease.take() {
                    lease.is_good = end.is_ok();
                }
                end.map_err(|error| io::Error::new(ErrorKind::ConnectionAborted, trouble(error).to_string()))?;
            }
        }
        Ok(0)
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        if let (Some(data), Some(mut lease)) = (self.data.take(), self.lease.take()) {
            lease.breaks_off(Some(data));
        }
    }
}

impl Place for Ftp {
    fn list(&self, folder: Pieces) -> Answer<Vec<Item>> {
        self.with(true, |line| self.list_in(line, &path_of(folder)))
    }

    fn size_of(&self, file: Pieces) -> Answer<Option<u64>> {
        let quick = self.with(true, |line| match line.ftp.size(path_of(file)) {
            Ok(size) => Ok(Some(size as u64)),
            Err(error @ (FtpError::ConnectionError(_) | FtpError::DataConnectionAlreadyOpen)) => Err(trouble(error)),
            Err(error) if is_status(&error, &[Status::NotAvailable]) => Err(trouble(error)),
            Err(_) => Ok(None),
        })?;
        // It may only not want to say it.
        if quick.is_some() {
            Ok(quick)
        } else {
            Ok(self.about(file)?.map(|item| item.size))
        }
    }

    fn seems_taken(&self, path: Pieces) -> bool {
        self.with(true, |line| Ok(line.ftp.size(path_of(path)).is_ok())).unwrap_or(false)
    }

    fn read(&self, file: Pieces, from: u64) -> Answer<Box<dyn Read + Send>> {
        let path = path_of(file);
        loop {
            let mut lease = self.lease()?;
            let line = lease.line()?;
            let data = resumed(line, from).and_then(|()| line.ftp.retr_as_stream(&path));
            match data {
                Ok(data) => return Ok(Box::new(Reading { data: Some(data), lease: Some(lease) })),
                Err(error) if from > 0 && is_about_rest(&error) => return Err(Trouble::CannotGoOn),
                Err(error) => match trouble(error) {
                    Trouble::Broken(_) if lease.is_used => lease.breaks_off(None),
                    Trouble::Broken(reason) => {
                        lease.breaks_off(None);
                        return Err(Trouble::Broken(reason));
                    }
                    error => return Err(error),
                },
            }
        }
    }

    fn write(&self, file: Pieces, content: &mut dyn Read, _size: u64, from: u64) -> Answer<()> {
        let path = path_of(file);
        let mut lease = self.lease()?;
        let line = lease.line()?;
        let data = if from > 0 { line.ftp.append_with_stream(&path) } else { line.ftp.put_with_stream(&path) };
        let mut data = match data {
            Ok(data) => data,
            Err(error) if from > 0 && is_status(&error, &UNKNOWN) => return Err(Trouble::CannotGoOn),
            Err(error) => {
                let error = trouble(error);
                if matches!(error, Trouble::Broken(_)) {
                    lease.breaks_off(None);
                }
                return Err(error);
            }
        };
        let mut buffer = vec![0; STEP];
        let mut is_empty = true;
        let result = loop {
            let count = match content.read(&mut buffer) {
                Ok(0) => break data.flush().map_err(|error| of_network(&error)),
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                // Whoever gave the content knows better what is wrong with it.
                Err(error) => break Err(Trouble::Words(error.to_string())),
            };
            is_empty = false;
            if let Err(error) = data.write_all(&buffer[..count]) {
                break Err(of_network(&error));
            }
        };
        if let Err(error) = result {
            lease.breaks_off(Some(data));
            return Err(error);
        }
        if is_empty && self.server.is_encrypted {
            // The server may have said something for the next connection. Closing before that is read looks to it as if the
            // file had broken off. Nothing else comes, so this only waits for a moment.
            let _ = data.get_ref().get_ref().set_read_timeout(Some(HURRY));
            let _ = data.read(&mut [0]);
        }
        data.finish().map_err(|error| {
            let error = trouble(error);
            if matches!(error, Trouble::Broken(_)) {
                lease.breaks_off(None);
            }
            error
        })
    }

    fn make_folder(&self, path: Pieces) -> Answer<()> {
        self.with(false, |line| line.ftp.mkdir(path_of(path)).map_err(trouble))
    }

    fn rename(&self, from: Pieces, to: Pieces) -> Answer<()> {
        self.with(false, |line| line.ftp.rename(path_of(from), path_of(to)).map_err(trouble))
    }

    fn remove_file(&self, path: Pieces) -> Answer<()> {
        self.with(false, |line| line.ftp.rm(path_of(path)).map_err(trouble))
    }

    fn remove_folder(&self, path: Pieces) -> Answer<()> {
        self.with(false, |line| {
            // Some servers do not remove the folder that they are in.
            let _ = line.ftp.cwd("/");
            line.ftp.rmdir(path_of(path)).map_err(trouble)
        })
    }

    fn goes_on(&self) -> bool {
        true
    }

    fn can_move(&self) -> bool {
        true
    }

    fn set_modified(&self, file: Pieces, modified: u64) {
        let _ = self.with(false, |line| {
            if line.sets_times && modified > 0 {
                let _ = line.ftp.custom_command(format!("MFMT {} {}", lists::stamp(modified), path_of(file)), &[Status::File]);
            }
            Ok(())
        });
    }
}

fn resumed(line: &mut Line, from: u64) -> FtpResult<()> {
    line.ftp.resume_transfer(usize::try_from(from).unwrap_or(usize::MAX))
}

/// A server that cannot begin in the middle of a file says so with one of these.
fn is_about_rest(error: &FtpError) -> bool {
    is_status(error, &UNKNOWN) || is_status(error, &[Status::BadSequence, Status::PageTypeUnknown])
}

impl Drop for Ftp {
    fn drop(&mut self) {
        self.close();
    }
}

/// Closes connections that nobody needs any more, on one thread for all servers, which ends with the last of them.
fn close_later(pool: &Arc<Pool>) {
    static WATCHED: Mutex<Option<Vec<Weak<Pool>>>> = Mutex::new(None);
    let held = || WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut watched = held();
    if let Some(pools) = &mut *watched {
        if !pools.iter().any(|known| known.as_ptr() == Arc::as_ptr(pool)) {
            pools.push(Arc::downgrade(pool));
        }
        return;
    }
    let thread = std::thread::Builder::new().name("ftp".into()).spawn(move || loop {
        std::thread::sleep(LONGEST_IDLE / 8);
        let mut watched = held();
        let pools: Vec<Arc<Pool>> = watched.iter().flatten().filter_map(Weak::upgrade).collect();
        let mut old = Vec::new();
        let mut is_needed = false;
        for pool in &pools {
            let mut lines = pool.held();
            let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut lines.idle).into_iter().partition(|(_, since)| since.elapsed() >= LONGEST_IDLE);
            lines.idle = kept;
            is_needed |= lines.out > 0 || !lines.idle.is_empty();
            old.extend(gone);
        }
        *watched = is_needed.then(|| pools.iter().map(Arc::downgrade).collect());
        drop(watched);
        // Said goodbye to without holding up anybody.
        for (mut line, _) in old {
            let _ = line.ftp.get_ref().set_read_timeout(Some(HURRY));
            let _ = line.ftp.quit();
        }
        if !is_needed {
            return;
        }
    });
    if thread.is_ok() {
        *watched = Some(vec![Arc::downgrade(pool)]);
    }
}

//! A small FTP server over a temporary folder, with the faults that real ones have.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use super::super::lists::stamp;

#[derive(Default)]
pub struct Habits {
    /// Only knows `LIST`.
    pub is_old: bool,
    /// Writes names in Latin-1.
    pub is_latin: bool,
    pub refuses_rest: bool,
    /// Does not put a file in the place of another one.
    pub never_replaces: bool,
    /// How to encrypt, if it does.
    pub versions: Option<&'static [&'static rustls::SupportedProtocolVersion]>,
    /// The next connections for files break off after so many bytes, the last one first.
    pub cuts: Mutex<Vec<u64>>,
    /// So many at once are let in.
    pub most: usize,
    /// Hangs up after so many commands.
    pub most_commands: usize,
    /// All commands that came.
    pub heard: Mutex<Vec<String>>,
    pub connections: AtomicUsize,
}

pub struct FtpServer {
    pub port: u16,
    pub habits: Arc<Habits>,
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

fn encrypted(stream: TcpStream, config: &Arc<ServerConfig>) -> Box<dyn Stream> {
    Box::new(StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), stream))
}

pub fn certificate() -> &'static [u8] {
    include_bytes!("certificate.der")
}

impl FtpServer {
    pub fn start(root: &Path, habits: Habits) -> FtpServer {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let habits = Arc::new(habits);
        let config = habits.versions.map(|versions| {
            let certificate = CertificateDer::from(certificate().to_vec());
            let key = PrivateKeyDer::try_from(include_bytes!("key.der").to_vec()).unwrap();
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = ServerConfig::builder_with_provider(provider).with_protocol_versions(versions).unwrap();
            Arc::new(config.with_no_client_auth().with_single_cert(vec![certificate], key).unwrap())
        });
        let (root, own) = (root.to_path_buf(), habits.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (root, habits, config) = (root.clone(), own.clone(), config.clone());
                std::thread::spawn(move || {
                    habits.connections.fetch_add(1, Ordering::SeqCst);
                    let _ = Session { root, habits: habits.clone(), config, folder: "/".into(), rest: 0, from: None, data: None, is_private: false }.run(stream);
                    habits.connections.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        FtpServer { port, habits }
    }

    pub fn has_heard(&self, start: &str) -> usize {
        self.habits.heard.lock().unwrap().iter().filter(|line| line.starts_with(start)).count()
    }
}

struct Session {
    root: PathBuf,
    habits: Arc<Habits>,
    config: Option<Arc<ServerConfig>>,
    folder: String,
    rest: u64,
    from: Option<PathBuf>,
    data: Option<TcpListener>,
    is_private: bool,
}

enum Reply {
    Line(String),
    /// The connection is gone.
    Gone,
}

impl Session {
    fn decode(&self, bytes: &[u8]) -> String {
        if self.habits.is_latin { bytes.iter().map(|byte| char::from(*byte)).collect() } else { String::from_utf8(bytes.to_vec()).unwrap() }
    }

    fn encode(&self, text: &str) -> Vec<u8> {
        if self.habits.is_latin { text.chars().map(|letter| letter as u32 as u8).collect() } else { text.as_bytes().to_vec() }
    }

    fn run(mut self, stream: TcpStream) -> io::Result<()> {
        let plain = stream.try_clone()?;
        let mut control: BufReader<Box<dyn Stream>> = BufReader::new(Box::new(stream));
        if self.habits.most > 0 && self.habits.connections.load(Ordering::SeqCst) > self.habits.most {
            return control.get_mut().write_all(b"421 Too many connections\r\n");
        }
        control.get_mut().write_all(b"220-Welcome\r\n here\r\n220 Ready\r\n")?;
        for number in 1.. {
            if self.habits.most_commands > 0 && number > self.habits.most_commands {
                break;
            }
            let mut line = Vec::new();
            if control.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            let line = self.decode(&line).trim_end_matches(['\r', '\n']).to_string();
            self.habits.heard.lock().unwrap().push(line.clone());
            let (command, argument) = line.split_once(' ').unwrap_or((&line, ""));
            if command == "AUTH" {
                let Some(config) = self.config.clone() else {
                    control.get_mut().write_all(b"502 No\r\n")?;
                    continue;
                };
                control.get_mut().write_all(b"234 Go on\r\n")?;
                control = BufReader::new(encrypted(plain.try_clone()?, &config));
                continue;
            }
            match self.answer(command, argument, &mut control)? {
                Reply::Line(reply) => {
                    let bytes = self.encode(&reply);
                    control.get_mut().write_all(&bytes)?;
                    control.get_mut().write_all(b"\r\n")?;
                }
                Reply::Gone => {
                    let _ = plain.shutdown(std::net::Shutdown::Both);
                    return Ok(());
                }
            }
            if command == "QUIT" {
                return Ok(());
            }
        }
        Ok(())
    }

    fn whole(&self, path: &str) -> String {
        if path.starts_with('/') { path.to_string() } else { format!("{}/{path}", self.folder.trim_end_matches('/')) }
    }

    fn real(&self, path: &str) -> PathBuf {
        self.whole(path).split('/').filter(|piece| !piece.is_empty()).fold(self.root.clone(), |path, piece| {
            assert!(piece != "..", "a path led out of the folder");
            path.join(piece)
        })
    }

    fn open(&mut self, control: &mut BufReader<Box<dyn Stream>>) -> io::Result<(Box<dyn Stream>, TcpStream)> {
        let listener = self.data.take().ok_or(io::ErrorKind::NotConnected)?;
        control.get_mut().write_all(b"150 Here it comes\r\n")?;
        let (stream, _) = listener.accept()?;
        let plain = stream.try_clone()?;
        let stream = match &self.config {
            Some(config) if self.is_private => encrypted(stream, config),
            _ => Box::new(stream),
        };
        Ok((stream, plain))
    }

    fn list(&self, is_standard: bool) -> Vec<u8> {
        let mut text = String::new();
        for entry in fs::read_dir(self.real("")).unwrap().flatten() {
            let (about, name) = (entry.metadata().unwrap(), entry.file_name().to_string_lossy().into_owned());
            let modified = stamp(about.modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64);
            if is_standard {
                text += &format!("type={};size={};modify={modified}; {name}\r\n", if about.is_dir() { "dir" } else { "file" }, about.len());
            } else {
                let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][modified[4..6].parse::<usize>().unwrap() - 1];
                text += &format!("{}rw-r--r-- 1 me us {} {month} {} {} {name}\r\n", if about.is_dir() { "d" } else { "-" }, about.len(), &modified[6..8], &modified[..4]);
            }
        }
        self.encode(&text)
    }

    /// Passes bytes on, until they end or this one is to break off.
    fn pass(&self, mut from: impl Read, mut to: impl Write, plain: &TcpStream) -> io::Result<bool> {
        let mut left = self.habits.cuts.lock().unwrap().pop();
        let mut buffer = [0; 4096];
        loop {
            let room = left.map_or(buffer.len() as u64, |left| left.min(buffer.len() as u64)) as usize;
            if room == 0 {
                let _ = to.flush();
                // What is on its way arrives, and then nothing more.
                std::thread::sleep(std::time::Duration::from_millis(20));
                let _ = plain.shutdown(std::net::Shutdown::Both);
                return Ok(false);
            }
            let count = match from.read(&mut buffer[..room]) {
                Ok(0) => break,
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
                count => count?,
            };
            to.write_all(&buffer[..count])?;
            left = left.map(|left| left - count as u64);
        }
        to.flush()?;
        Ok(true)
    }

    fn answer(&mut self, command: &str, argument: &str, control: &mut BufReader<Box<dyn Stream>>) -> io::Result<Reply> {
        let line = |text: &str| Ok(Reply::Line(text.to_string()));
        let gone = "550 No such file";
        let rest = std::mem::take(&mut self.rest);
        match command {
            "USER" => line("331 Password"),
            "PASS" if argument == "secret%" || argument == "guest@uniview" => line("230 Welcome"),
            "PASS" => line("530 Login incorrect"),
            "FEAT" if self.habits.is_old => line("211 No features"),
            "FEAT" => line("211-Features:\r\n MLST type*;size*;modify*;\r\n UTF8\r\n MFMT\r\n REST STREAM\r\n211 End"),
            "OPTS" | "TYPE" | "NOOP" | "PBSZ" => line("200 Good"),
            "PROT" => {
                self.is_private = true;
                line("200 Good")
            }
            "PWD" => line("257 \"/home/max \"\"x\"\"\" is here"),
            "CWD" if self.real(argument).is_dir() => {
                self.folder = self.whole(argument);
                line("250 Good")
            }
            "PASV" => {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
                let SocketAddr::V4(address) = listener.local_addr()? else { return Ok(Reply::Gone) };
                self.data = Some(listener);
                // An address that only a server behind a router knows.
                Ok(Reply::Line(format!("227 Entering Passive Mode (10,0,0,1,{},{})", address.port() >> 8, address.port() & 255)))
            }
            "MLSD" if self.habits.is_old => line("500 What?"),
            "LIST" | "MLSD" => {
                let text = self.list(command == "MLSD");
                let (mut data, _) = self.open(control)?;
                data.write_all(&text)?;
                data.flush()?;
                drop(data);
                line("226 Done")
            }
            "REST" if self.habits.refuses_rest => line("502 No"),
            "REST" => {
                self.rest = argument.parse().unwrap();
                line("350 From there")
            }
            "SIZE" => match fs::metadata(self.real(argument)).ok().filter(|about| about.is_file()) {
                Some(about) => Ok(Reply::Line(format!("213 {}", about.len()))),
                None => line(gone),
            },
            "RETR" => {
                let Ok(mut file) = fs::File::open(self.real(argument)) else { return line(gone) };
                file.seek(SeekFrom::Start(rest))?;
                let (data, plain) = self.open(control)?;
                match self.pass(file, data, &plain) {
                    Ok(true) => line("226 Done"),
                    Ok(false) => Ok(Reply::Gone),
                    Err(_) => line("426 Broken off"),
                }
            }
            "STOR" | "APPE" => {
                let mut how = fs::OpenOptions::new();
                let how = if command == "APPE" { how.append(true).create(true) } else { how.write(true).create(true).truncate(true) };
                let Ok(file) = how.open(self.real(argument)) else { return line("553 Not that name") };
                let (data, plain) = self.open(control)?;
                match self.pass(data, file, &plain) {
                    Ok(true) => line("226 Done"),
                    Ok(false) => Ok(Reply::Gone),
                    Err(_) => line("426 Broken off"),
                }
            }
            "MFMT" => {
                let (time, path) = argument.split_once(' ').unwrap();
                assert_eq!(time.len(), 14);
                if self.real(path).is_file() { Ok(Reply::Line(format!("213 Modify={time}; {path}"))) } else { line(gone) }
            }
            "MKD" => line(if fs::create_dir(self.real(argument)).is_ok() { "257 Made" } else { "550 It is there" }),
            "RMD" => line(if fs::remove_dir(self.real(argument)).is_ok() { "250 Gone" } else { "550 Not empty" }),
            "DELE" => line(if fs::remove_file(self.real(argument)).is_ok() { "250 Gone" } else { gone }),
            "RNFR" => {
                let from = self.real(argument);
                let is_there = from.exists();
                self.from = is_there.then_some(from);
                line(if is_there { "350 To what?" } else { gone })
            }
            "RNTO" => {
                let (from, to) = (self.from.take().unwrap(), self.real(argument));
                if self.habits.never_replaces && to.exists() {
                    return line("553 It is there");
                }
                line(if fs::rename(from, to).is_ok() { "250 Done" } else { "550 No" })
            }
            "QUIT" => line("221 Bye"),
            _ => line(gone),
        }
    }
}

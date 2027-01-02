//! Whole ways, with a server of our own in this process. Nothing here leaves this computer.

mod server;

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;

use super::address::Address;
use super::certificate::fingerprint;
use super::ftp::Ftp;
use super::place::{Place, Trouble};
use super::store::Server;
use super::*;
use crate::ops::testing::{add, listing, tree, FakeBin, FakeHost};
use crate::ops::transfer::Conflict;
use crate::item::Progress;
use crate::ops::work::{Choice, Host, JobKind, Question};
use server::{FtpServer, Habits};

/// A server with a folder of its own, and the connection to it.
struct There {
    _folder: TempDir,
    root: PathBuf,
    server: FtpServer,
    ftp: Arc<Ftp>,
}

fn login(port: u16) -> Server {
    Server { name: "Test".into(), host: "127.0.0.1".into(), port, user: "max".into(), is_encrypted: false, ..Server::default() }
}

fn there(files: &[(&str, &str)], habits: Habits) -> There {
    let (folder, root) = tree(files);
    let server = FtpServer::start(&root, habits);
    let ftp = Arc::new(Ftp::new(login(server.port), "secret%".into()));
    There { _folder: folder, root, server, ftp }
}

impl There {
    fn path(&self, below: &str) -> PathBuf {
        let root = login(self.server.port).root().unwrap();
        below.split('/').filter(|piece| !piece.is_empty()).fold(Address::of_root(root), |path, piece| path.join(piece)).path()
    }

    fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = self.ftp.list(&Address::of(&self.path(folder)).unwrap().pieces).unwrap().into_iter().map(|item| item.name).collect();
        names.sort();
        names
    }
}

/// Also takes back what was in vain.
struct Ear {
    fake: FakeHost,
    back: AtomicU64,
}

impl Progress for Ear {
    fn goes_on(&self) -> bool {
        self.fake.goes_on()
    }
    fn bytes(&self, count: u64) {
        self.fake.bytes(count);
    }
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {
        self.fake.file_done();
    }
}

impl Host for Ear {
    fn adds(&self, _: u64, _: u64) {}
    fn ends_count(&self) {}
    fn waits_for_count(&self) {}
    fn leaves_out(&self, _: u64, _: u64) {}
    fn takes_back(&self, bytes: u64) {
        self.back.fetch_add(bytes, Ordering::SeqCst);
    }
    fn skips(&self) {
        self.fake.skips();
    }
    fn fails(&self, path: &Path, reason: String) {
        self.fake.fails(path, reason);
    }
    fn asks(&self, question: Question) -> Choice {
        self.fake.asks(question)
    }
    fn is_ended(&self) -> bool {
        self.fake.is_ended()
    }
    fn lets_go(&self, _: &Path) {}
}

impl Ear {
    fn problems(&self) -> Vec<String> {
        self.fake.problems()
    }

    fn files(&self) -> u64 {
        self.fake.files.load(Ordering::SeqCst)
    }

    /// The bytes that are really there.
    fn bytes_done(&self) -> u64 {
        self.fake.bytes.load(Ordering::SeqCst) - self.back.load(Ordering::SeqCst)
    }
}

struct Ran {
    host: Ear,
    made: Vec<PathBuf>,
    has_undo: bool,
}

fn run_with(fake: FakeHost, all: &[&There], kind: JobKind, sources: &[PathBuf], target: Option<&Path>, conflict: Conflict, verify: bool) -> Ran {
    let places: HashMap<Root, Arc<dyn Place>> = all.iter().map(|there| (login(there.server.port).root().unwrap(), there.ftp.clone() as Arc<dyn Place>)).collect();
    let request = Request { kind, sources: sources.to_vec(), target: target.map(Path::to_path_buf), conflict, verify };
    let plan = job::prepare(&request, &|address| places.get(&address.root).cloned().ok_or_else(|| "unknown".into())).unwrap();
    let bin = FakeBin::new();
    let host = Ear { fake, back: AtomicU64::new(0) };
    let (made, step) = plan.run(&host, &bin);
    Ran { host, made, has_undo: !step.is_empty() }
}

fn run(there: &There, kind: JobKind, sources: &[PathBuf], target: Option<&Path>, conflict: Conflict) -> Ran {
    run_with(FakeHost::new(), &[there], kind, sources, target, conflict, false)
}

fn files() -> [(&'static str, &'static str); 6] {
    [("Gärten & 100%/a b.txt", "one"), ("Gärten & 100%/sub/ü#.txt", "two"), ("empty/", ""), ("c.txt", "three"), ("nothing.txt", ""), ("x%20y.txt", "four")]
}

fn no_parts(root: &Path) {
    assert!(!listing(root).iter().any(|name| name.contains("uniview-part")), "{:?}", listing(root));
}

#[test]
fn lists_folders() {
    for is_old in [false, true] {
        let there = there(&files(), Habits { is_old, ..Habits::default() });
        assert_eq!(there.names(""), ["Gärten & 100%", "c.txt", "empty", "nothing.txt", "x%20y.txt"]);
        assert_eq!(there.names("Gärten & 100%"), ["a b.txt", "sub"]);
        assert!(there.names("empty").is_empty());
        let items = there.ftp.list(&[]).unwrap();
        let file = items.iter().find(|item| item.name == "c.txt").unwrap();
        assert!(file.size == 5 && file.modified > 1_600_000_000_000 && !file.is_folder());
        assert!(items.iter().any(|item| item.name == "empty" && item.is_folder()));
        assert!(matches!(there.ftp.list(&["gone".into()]), Err(Trouble::Words(words)) if words.contains("No such file")));
        // One connection was enough for all of it.
        assert_eq!(there.server.has_heard("USER"), 1);
    }
}

#[test]
fn writes_names_as_an_old_server_does() {
    let there = there(&[("Gärten/ä.txt", "one")], Habits { is_old: true, is_latin: true, ..Habits::default() });
    // The path is known before the letters of the server are.
    assert_eq!(there.names("Gärten"), ["ä.txt"]);
    let (_folder, root) = tree(&[("ö.txt", "two")]);
    let ran = run(&there, JobKind::Copy, &[root.join("ö.txt")], Some(&there.path("Gärten")), Conflict::Both);
    assert_eq!(ran.host.problems(), [""; 0]);
    assert_eq!(listing(&there.root), ["Gärten/", "Gärten/ä.txt=one", "Gärten/ö.txt=two"]);
}

#[test]
fn finds_out_what_is_wrong() {
    let there = there(&[], Habits::default());
    let fails = |server: Server, password: &str| Ftp::new(server, password.into()).list(&[]).unwrap_err();
    assert!(matches!(fails(login(there.server.port), "wrong"), Trouble::Password(words) if !words.contains("wrong")));
    assert_eq!(fails(Server { is_encrypted: true, ..login(there.server.port) }, "secret%"), Trouble::NoEncryption);
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(matches!(fails(login(free), ""), Trouble::Broken(_)));
    // Everybody may come in without a name.
    assert!(Ftp::new(Server { user: String::new(), ..login(there.server.port) }, String::new()).list(&[]).is_ok());
    assert_eq!(there.ftp.first_folder().unwrap(), "/home/max \"\"x\"\"");
}

#[test]
fn encrypts_when_the_certificate_is_known() {
    let started = Instant::now();
    for versions in [&[&rustls::version::TLS12][..], &[&rustls::version::TLS13][..]] {
        let versions: &'static [&'static rustls::SupportedProtocolVersion] = Box::leak(versions.to_vec().into_boxed_slice());
        let mut there = there(&[("a.txt", "one"), ("sub/b.txt", "two")], Habits { versions: Some(versions), ..Habits::default() });
        let server = Server { is_encrypted: true, ..login(there.server.port) };
        let Trouble::Certificate { fingerprint: shown, .. } = Ftp::new(server.clone(), "secret%".into()).list(&[]).unwrap_err() else { panic!("nobody asked") };
        assert_eq!(shown, fingerprint(server::certificate()));
        assert_eq!(shown.len(), 95);
        assert_eq!(there.server.has_heard("PASS"), 0, "a password went to a server that nobody knows");
        // Another one than the one that was good is no better.
        let other = Server { fingerprint: Some(shown.replace('A', "B").replace('0', "1")), ..server.clone() };
        assert!(matches!(Ftp::new(other, "secret%".into()).list(&[]), Err(Trouble::Certificate { .. })));
        there.ftp = Arc::new(Ftp::new(Server { fingerprint: Some(shown), ..server }, "secret%".into()));
        assert_eq!(there.names(""), ["a.txt", "sub"]);
        let (_folder, root) = tree(&[("up/c.txt", "three"), ("up/empty.txt", "")]);
        let down = run(&there, JobKind::Copy, &[there.path("a.txt"), there.path("sub")], Some(&root), Conflict::Both);
        let up = run(&there, JobKind::Copy, &[root.join("up")], Some(&there.path("sub")), Conflict::Both);
        assert_eq!((down.host.problems(), up.host.problems()), (vec![], vec![]));
        assert_eq!(listing(&root), ["a.txt=one", "sub/", "sub/b.txt=two", "up/", "up/c.txt=three", "up/empty.txt="]);
        assert_eq!(listing(&there.root), ["a.txt=one", "sub/", "sub/b.txt=two", "sub/up/", "sub/up/c.txt=three", "sub/up/empty.txt="]);
        assert!(there.server.has_heard("PROT P") > 0);
    }
    // Each side could wait for the other one until its patience is over, and nobody would see why.
    assert!(started.elapsed() < Duration::from_secs(15), "it took {:?}", started.elapsed());
}

#[test]
fn copies_trees_both_ways() {
    for is_old in [false, true] {
        let there = there(&files(), Habits { is_old, ..Habits::default() });
        let (_folder, root) = tree(&[]);
        let all: Vec<PathBuf> = there.names("").iter().map(|name| there.path(name)).collect();
        let down = run_with(FakeHost::new(), &[&there], JobKind::Copy, &all, Some(&root), Conflict::Ask, true);
        assert_eq!(down.host.problems(), [""; 0]);
        assert_eq!(listing(&root), listing(&there.root));
        assert_eq!((down.made.len(), down.host.files(), down.host.bytes_done()), (5, 5, 15));
        assert!(down.has_undo);
        let same = |path: &Path| fs::metadata(path).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        if !is_old {
            assert_eq!(same(&root.join("c.txt")), same(&there.root.join("c.txt")));
        }
        let back: Vec<PathBuf> = ["Gärten & 100%", "c.txt", "x%20y.txt"].iter().map(|name| root.join(name)).collect();
        let up = run_with(FakeHost::new(), &[&there], JobKind::Copy, &back, Some(&there.path("empty")), Conflict::Ask, true);
        assert_eq!(up.host.problems(), [""; 0]);
        assert!(!up.has_undo && up.made.contains(&there.path("empty/Gärten & 100%")));
        let below: Vec<String> = listing(&there.root).into_iter().filter_map(|name| name.strip_prefix("empty/").map(String::from)).filter(|name| !name.is_empty()).collect();
        assert_eq!(below, ["Gärten & 100%/", "Gärten & 100%/a b.txt=one", "Gärten & 100%/sub/", "Gärten & 100%/sub/ü#.txt=two", "c.txt=three", "x%20y.txt=four"]);
        no_parts(&there.root);
        no_parts(&root);
    }
}

#[test]
fn asks_about_equal_names() {
    for (conflict, expected) in [(Conflict::Skip, "sub/a.txt=here"), (Conflict::Replace, "sub/a.txt=there"), (Conflict::Both, "sub/a (2).txt=there")] {
        let there = there(&[("sub/a.txt", "there")], Habits::default());
        let (_folder, root) = tree(&[("sub/a.txt", "here")]);
        let ran = run(&there, JobKind::Copy, &[there.path("sub")], Some(&root), conflict);
        assert_eq!(ran.host.problems(), [""; 0]);
        assert!(listing(&root).contains(&expected.to_string()), "{:?}", listing(&root));
        // And the other way.
        let (_folder, root) = tree(&[("sub/a.txt", "here")]);
        run(&there, JobKind::Copy, &[root.join("sub")], Some(&there.path("")), conflict);
        let now = listing(&there.root);
        match conflict {
            Conflict::Skip => assert_eq!(now, ["sub/", "sub/a.txt=there"]),
            Conflict::Replace => assert_eq!(now, ["sub/", "sub/a.txt=here"]),
            _ => assert_eq!(now, ["sub/", "sub/a (2).txt=here", "sub/a.txt=there"]),
        }
    }
    let there = there(&[("A.txt", "there"), ("folder/", "")], Habits::default());
    let (_folder, root) = tree(&[("a.txt", "here"), ("folder", "a file")]);
    let host = FakeHost { answer: Choice::Replace, ..FakeHost::new() };
    let ran = run_with(host, &[&there], JobKind::Copy, &[root.join("a.txt"), root.join("folder")], Some(&there.path("")), Conflict::Ask, false);
    assert_eq!((ran.host.fake.asked.load(Ordering::SeqCst), ran.host.problems()), (1, vec![]));
    assert_eq!(listing(&there.root), ["A.txt=here", "folder (2)=a file", "folder/"]);
}

#[test]
fn replaces_where_the_server_does_not() {
    let there = there(&[("a.txt", "old")], Habits { never_replaces: true, ..Habits::default() });
    let (_folder, root) = tree(&[("a.txt", "new")]);
    let ran = run(&there, JobKind::Copy, &[root.join("a.txt")], Some(&there.path("")), Conflict::Replace);
    assert_eq!(ran.host.problems(), [""; 0]);
    assert_eq!(listing(&there.root), ["a.txt=new"]);
}

fn long() -> String {
    (0..60_000).map(|number| format!("{number},")).collect()
}

#[test]
fn goes_on_after_a_break() {
    let text = long();
    let size = text.len() as u64;
    let there = there(&[("big.txt", &text)], Habits { cuts: Mutex::new(vec![50_000, 100_000, 70_000]), ..Habits::default() });
    let (_folder, root) = tree(&[]);
    let down = run(&there, JobKind::Copy, &[there.path("big.txt")], Some(&root), Conflict::Ask);
    assert_eq!(down.host.problems(), [""; 0]);
    assert!(fs::read_to_string(root.join("big.txt")).unwrap() == text, "the file is not the same");
    assert_eq!(down.host.bytes_done(), size);
    assert!(there.server.has_heard("REST") >= 2, "it began anew each time");
    // And the other way. The list of the folder before is one connection more.
    *there.server.habits.cuts.lock().unwrap() = vec![50_000, 100_000, 70_000];
    fs::rename(root.join("big.txt"), root.join("up.txt")).unwrap();
    let up = run(&there, JobKind::Copy, &[root.join("up.txt")], Some(&there.path("")), Conflict::Ask);
    assert_eq!(up.host.problems(), [""; 0]);
    assert!(fs::read_to_string(there.root.join("up.txt")).unwrap() == text, "the file is not the same");
    assert_eq!(up.host.bytes_done(), size);
    assert!(there.server.has_heard("APPE") >= 1, "it began anew each time");
    no_parts(&there.root);
}

#[test]
fn begins_anew_where_it_cannot_go_on() {
    let text = long();
    let there = there(&[("big.txt", &text)], Habits { refuses_rest: true, cuts: Mutex::new(vec![100_000]), ..Habits::default() });
    let (_folder, root) = tree(&[]);
    let down = run(&there, JobKind::Copy, &[there.path("big.txt")], Some(&root), Conflict::Ask);
    assert_eq!(down.host.problems(), [""; 0]);
    assert!(fs::read_to_string(root.join("big.txt")).unwrap() == text);
    assert_eq!(down.host.bytes_done(), text.len() as u64);
}

#[test]
fn gives_up_in_the_end_and_leaves_nothing() {
    let text = long();
    let there = there(&[("big.txt", &text), ("small.txt", "one")], Habits { cuts: Mutex::new(vec![0; 40]), ..Habits::default() });
    let (_folder, root) = tree(&[]);
    let down = run(&there, JobKind::Move, &[there.path("big.txt")], Some(&root), Conflict::Ask);
    assert_eq!(down.host.problems().len(), 1);
    assert_eq!((listing(&root).len(), down.host.bytes_done()), (0, 0));
    assert!(there.root.join("big.txt").is_file());
}

#[test]
fn leaves_nothing_half_when_it_is_cancelled() {
    let text = long();
    let there = there(&[("big.txt", &text)], Habits::default());
    let (_folder, root) = tree(&[("up.txt", &text)]);
    let ends = || FakeHost { most_bytes: 150_000, ..FakeHost::new() };
    let down = run_with(ends(), &[&there], JobKind::Move, &[there.path("big.txt")], Some(&root), Conflict::Ask, false);
    let up = run_with(ends(), &[&there], JobKind::Move, &[root.join("up.txt")], Some(&there.path("")), Conflict::Ask, false);
    assert!(down.made.is_empty() && up.made.is_empty());
    assert_eq!((down.host.problems(), up.host.problems()), (vec![], vec![]));
    assert_eq!((listing(&root).len(), listing(&there.root).len()), (1, 1));
    // The next one works as if nothing had been.
    assert_eq!(there.names(""), ["big.txt"]);
}

#[test]
fn moves_files_to_and_from_a_server() {
    let there = there(&[("sub/a.txt", "one"), ("sub/deep/b.txt", "two"), ("keep.txt", "k")], Habits::default());
    let (_folder, root) = tree(&[("up/c.txt", "three")]);
    let down = run(&there, JobKind::Move, &[there.path("sub")], Some(&root), Conflict::Ask);
    let up = run(&there, JobKind::Move, &[root.join("up")], Some(&there.path("")), Conflict::Ask);
    assert_eq!((down.host.problems(), up.host.problems()), (vec![], vec![]));
    assert_eq!(listing(&root), ["sub/", "sub/a.txt=one", "sub/deep/", "sub/deep/b.txt=two"]);
    assert_eq!(listing(&there.root), ["keep.txt=k", "up/", "up/c.txt=three"]);
    // Undoing the first one would put the only copy into the bin.
    assert!(!down.has_undo && !up.has_undo);
}

#[test]
fn a_move_leaves_what_was_skipped() {
    let there = there(&[("sub/a.txt", "there"), ("sub/b.txt", "two")], Habits::default());
    let (_folder, root) = tree(&[("sub/a.txt", "here")]);
    run(&there, JobKind::Move, &[there.path("sub")], Some(&root), Conflict::Skip);
    assert_eq!(listing(&there.root), ["sub/", "sub/a.txt=there"]);
    assert_eq!(listing(&root), ["sub/", "sub/a.txt=here", "sub/b.txt=two"]);
}

#[test]
fn moves_on_one_server_without_copying() {
    let there = there(&[("a/x.txt", "one"), ("a/y.txt", "two"), ("b/a/x.txt", "old"), ("z.txt", "three")], Habits::default());
    let ran = run(&there, JobKind::Move, &[there.path("a"), there.path("z.txt")], Some(&there.path("b")), Conflict::Replace);
    assert_eq!(ran.host.problems(), [""; 0]);
    assert_eq!(listing(&there.root), ["b/", "b/a/", "b/a/x.txt=one", "b/a/y.txt=two", "b/z.txt=three"]);
    assert_eq!(there.server.has_heard("RETR") + there.server.has_heard("STOR"), 0);
    let into_itself = run(&there, JobKind::Move, &[there.path("b")], Some(&there.path("b/a")), Conflict::Ask);
    assert!(into_itself.host.problems()[0].contains("into itself"));
    assert!(there.root.join("b/a").is_dir());
}

#[test]
fn copies_from_one_server_to_another() {
    let (one, other) = (there(&[("sub/ä.txt", "one")], Habits::default()), there(&[], Habits { is_old: true, ..Habits::default() }));
    let ran = run_with(FakeHost::new(), &[&one, &other], JobKind::Copy, &[one.path("sub")], Some(&other.path("")), Conflict::Ask, true);
    assert_eq!(ran.host.problems(), [""; 0]);
    assert_eq!(listing(&other.root), ["sub/", "sub/ä.txt=one"]);
    // And into the same folder, beside the first one.
    run(&one, JobKind::Copy, &[one.path("sub/ä.txt")], Some(&one.path("sub")), Conflict::Both);
    assert_eq!(listing(&one.root), ["sub/", "sub/ä (2).txt=one", "sub/ä.txt=one"]);
}

#[test]
fn deletes_for_good() {
    let there = there(&files(), Habits::default());
    let ran = run(&there, JobKind::Delete, &[there.path("Gärten & 100%"), there.path("Gärten & 100%/sub"), there.path("c.txt")], None, Conflict::Ask);
    assert_eq!(ran.host.problems(), [""; 0]);
    assert_eq!((there.names(""), ran.host.files()), (["empty", "nothing.txt", "x%20y.txt"].map(String::from).to_vec(), 3));
}

#[test]
fn says_at_once_what_cannot_be_done() {
    let there = there(&[], Habits::default());
    let (_folder, root) = tree(&[("a.txt", "one"), ("b.zip", "no archive")]);
    let ftp = there.ftp.clone();
    let refuses = |kind: JobKind, source: PathBuf, target: Option<PathBuf>| {
        let request = Request { kind, sources: vec![source], target, conflict: Conflict::Ask, verify: false };
        assert!(concerns(&request));
        job::prepare(&request, &|_| Ok(ftp.clone() as Arc<dyn Place>)).err().unwrap()
    };
    let a = there.path("a.txt");
    assert!(refuses(JobKind::Trash, a.clone(), None).contains("for good"));
    assert!(refuses(JobKind::Pack, a.clone(), Some(root.join("x.zip"))).contains("this computer"));
    assert!(refuses(JobKind::Copy, a.clone(), Some(root.join("gone"))).contains("not there"));
    assert!(refuses(JobKind::Delete, there.path(""), None).contains("all that is there"));
    assert!(!there.server.habits.heard.lock().unwrap().iter().any(|line| line.starts_with("USER")), "a server was asked");
}

#[test]
fn keeps_few_connections() {
    let text = long();
    let there = there(&[("big.txt", &text), ("a.txt", "one")], Habits::default());
    let path = ["big.txt".to_string()];
    let mut open: Vec<_> = (0..3).map(|_| there.ftp.read(&path, 0).unwrap()).collect();
    let mut some = [0; 100];
    open[0].read_exact(&mut some).unwrap();
    assert_eq!(there.server.habits.connections.load(Ordering::SeqCst), 3);
    // A fourth one waits until one of them is done.
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| there.names(""));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiting.is_finished());
        let mut rest = String::new();
        open.remove(1).read_to_string(&mut rest).unwrap();
        assert!(rest == text);
        assert_eq!(waiting.join().unwrap(), ["a.txt", "big.txt"]);
    });
    assert_eq!(there.server.has_heard("USER"), 3);
    drop(open);
    there.ftp.close();
    assert!(there.ftp.list(&[]).is_err());
}

#[test]
fn connects_again_when_the_server_hung_up() {
    // So many as it takes to log in and to list one folder.
    let there = there(&[("a.txt", "one")], Habits { most_commands: 8, ..Habits::default() });
    for _ in 0..3 {
        assert_eq!(there.names(""), ["a.txt"]);
    }
    assert_eq!(there.server.has_heard("USER"), 3);
}

#[test]
fn waits_where_only_one_may_come_in() {
    let there = there(&[("a.txt", "one")], Habits { most: 1, ..Habits::default() });
    let mut file = there.ftp.read(&["a.txt".into()], 0).unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| there.names(""));
        std::thread::sleep(Duration::from_millis(100));
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!((text.as_str(), waiting.join().unwrap()), ("one", vec!["a.txt".to_string()]));
    });
}

#[test]
fn makes_and_renames() {
    let there = there(&[("a.txt", "one"), ("b.txt", "two"), ("ü 100%/", "")], Habits::default());
    let pair = |from: &str, to: &str| (Address::of(&there.path(from)).unwrap(), Address::of(&there.path(to)).unwrap());
    rename_in(&*there.ftp, &[pair("a.txt", "A.txt"), pair("ü 100%", "ö #")]).unwrap();
    assert_eq!(listing(&there.root), ["A.txt=one", "b.txt=two", "ö #/"]);
    // The first one goes back when the second one cannot be done.
    assert!(rename_in(&*there.ftp, &[pair("A.txt", "c.txt"), pair("b.txt", "ö #")]).is_err());
    assert_eq!(listing(&there.root), ["A.txt=one", "b.txt=two", "ö #/"]);
    rename_in(&*there.ftp, &[pair("A.txt", "c.txt"), pair("b.txt", "a.txt")]).unwrap();
    assert_eq!(listing(&there.root), ["a.txt=two", "c.txt=one", "ö #/"]);
}

#[test]
fn searches_below_a_folder() {
    let there = there(&[("a/plan.pdf", "1"), ("a/b/Plan 2.pdf", "22"), ("c.txt", ""), ("a/b/.plan", "")], Habits::default());
    let query = scan::Query { words: "plan".into(), ..scan::Query::default() };
    let find = |most: usize, shows_hidden: bool| search_in(&*there.ftp, &Address::of(&there.path("")).unwrap(), &query, shows_hidden, most, &|| false, &|_, _| {}).unwrap();
    let names = |items: &[Item]| items.iter().map(|item| item.name.clone()).collect::<Vec<_>>();
    let (items, is_cut) = find(100, false);
    assert_eq!((names(&items), is_cut), (vec!["a/b/Plan 2.pdf".to_string(), "a/plan.pdf".into()], false));
    assert_eq!(find(100, true).0.len(), 3);
    assert!(find(1, false).1);
    assert!(search(Path::new("phone://x/DCIM"), &query, false, 9, &|| false, &|_, _| {}).unwrap_err().contains("cannot search"));
}

#[test]
fn fetches_a_file_to_look_at_it() {
    let there = there(&[("sub/ä.txt", "one")], Habits::default());
    let folder = tempfile::tempdir().unwrap();
    let address = Address::of(&there.path("sub/ä.txt")).unwrap();
    let fetch = || fetched_in(folder.path(), &*there.ftp, &address).unwrap();
    let path = fetch();
    assert_eq!((fs::read_to_string(&path).unwrap().as_str(), path.file_name().unwrap().to_str()), ("one", Some("ä.txt")));
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    assert_eq!(fetch(), path);
    assert_eq!(there.server.has_heard("RETR"), 1);
    assert!(fetched_in(folder.path(), &*there.ftp, &Address::of(&there.path("sub")).unwrap()).is_err());
    assert!(fetched_in(folder.path(), &*there.ftp, &Address::of(&there.path("gone")).unwrap()).is_err());
    #[allow(clippy::permissions_set_readonly_false)]
    {
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
    }
}

#[test]
fn names_from_elsewhere_stay_in_their_folder() {
    for bad in ["..", ".", "", "../../x", "..\\x", "C:\\x", "a/b"] {
        let name = job::name_here(bad);
        assert!(!name.contains(['/', '\\']) && !matches!(name.as_str(), "" | "." | ".."), "{bad} became {name}");
    }
    if cfg!(windows) {
        assert_eq!(job::name_here("12:30 what?.jpg"), "12_30 what_.jpg");
    }
}

#[test]
fn files_of_servers_are_not_taken_for_files_here() {
    for path in ["ftp://h/a.zip", "ftp://h/a.zip/b.stp", "phone://x/DCIM/a.jpg", "FTP://h/a"] {
        let path = Path::new(path);
        assert!(refuse(path).unwrap_err().contains("copy it here first"), "{path:?}");
        assert!(crate::ops::plan::whole(path).is_err());
        assert!(crate::ops::copy_all(&[path.to_path_buf()], &std::env::temp_dir(), &Nobody).is_err());
        assert_eq!(crate::archive::split(path), None);
        assert!(!crate::archive::may_be_inside(path));
    }
    assert!(refuse(Path::new("sftp://h/a")).unwrap_err().contains("SFTP"));
    assert_eq!(refuse_any(&[PathBuf::from("C:\\a"), "/a".into()]), Ok(()));
    assert!(refuse_any(&[PathBuf::from("/a"), "ftp://h/a".into()]).is_err());
}

struct Nobody;

impl Progress for Nobody {
    fn goes_on(&self) -> bool {
        true
    }
    fn bytes(&self, _: u64) {}
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {}
}

#[test]
fn removes_old_files_of_its_own() {
    let (_folder, root) = tree(&[("old/a", "1"), ("b", "2")]);
    tidy_in(&root, Duration::from_secs(3600));
    assert_eq!(listing(&root).len(), 3);
    tidy_in(&root, Duration::ZERO);
    assert_eq!(listing(&root).len(), 0);
    add(&root, &[]);
}

#[test]
fn goes_to_the_page_as_it_expects() {
    let server = Server { start: "/home/max 1".into(), ..login(2121) };
    let text = serde_json::to_value(shown(server).unwrap()).unwrap();
    assert_eq!((text["address"].as_str(), text["path"].as_str(), text["isEncrypted"].as_bool()), (Some("ftp://max@127.0.0.1:2121"), Some("ftp://max@127.0.0.1:2121/home/max 1"), Some(false)));
    let tested = Tested::Certificate { text: "x".into(), fingerprint: "AB".into() };
    assert_eq!(serde_json::to_string(&tested).unwrap(), r#"{"kind":"certificate","text":"x","fingerprint":"AB"}"#);
    let root = login(21).root().unwrap();
    let asks = asked(&root, &Trouble::Password("why".into())).unwrap();
    assert_eq!(serde_json::to_string(&asks).unwrap(), r#"{"address":"ftp://max@127.0.0.1","kind":"password","text":"why","fingerprint":null}"#);
    assert!(asked(&root, &Trouble::words("x")).is_none());
}

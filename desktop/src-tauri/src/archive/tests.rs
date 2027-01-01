use ::tar::{Builder, EntryType, Header};
use ::zip::write::SimpleFileOptions;
use ::zip::{CompressionMethod, ZipArchive, ZipWriter};
use flate2::write::GzEncoder;
use flate2::Compression;

use super::*;

/// Counts, and ends after so many bytes.
struct Counter {
    files: AtomicU64,
    bytes: AtomicU64,
    most: u64,
}

impl Counter {
    fn new(most: u64) -> Self {
        Self { files: AtomicU64::new(0), bytes: AtomicU64::new(0), most }
    }

    fn seen(&self) -> (u64, u64) {
        (self.files.load(Ordering::Relaxed), self.bytes.load(Ordering::Relaxed))
    }
}

impl Progress for Counter {
    fn goes_on(&self) -> bool {
        self.bytes.load(Ordering::Relaxed) < self.most
    }
    fn bytes(&self, count: u64) {
        self.bytes.fetch_add(count, Ordering::Relaxed);
    }
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }
}

/// An archive of files with these names and contents. A name that ends with `/` is a folder.
fn make(path: &Path, files: &[(&str, &str)]) {
    let mut archive = ZipWriter::new(File::create(path).unwrap());
    for (name, text) in files {
        if name.ends_with('/') {
            archive.add_directory(*name, SimpleFileOptions::default()).unwrap();
        } else {
            archive.start_file(*name, SimpleFileOptions::default()).unwrap();
            archive.write_all(text.as_bytes()).unwrap();
        }
    }
    archive.finish().unwrap();
}

fn names(items: Vec<Item>) -> Vec<(String, bool)> {
    let mut names: Vec<(String, bool)> =
        items.into_iter().map(|item| (item.is_folder(), item.name)).map(|(is_folder, name)| (name, is_folder)).collect();
    names.sort();
    names
}

/// The paths of all files and folders below a folder, with `/`.
fn tree(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(next) = waiting.pop() {
        for item in fs::read_dir(next).unwrap().flatten() {
            let path = item.path();
            found.push(path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/"));
            if path.is_dir() {
                waiting.push(path);
            }
        }
    }
    found.sort();
    found
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn finds_the_archive_in_a_path() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("Job.ZIP");
    make(&archive, &[("a.txt", "a")]);
    fs::create_dir_all(folder.path().join("old.zip/sub")).unwrap();
    assert_eq!(split(&archive), Some((archive.clone(), String::new())));
    assert_eq!(split(&archive.join("CAD").join("a.stp")), Some((archive.clone(), "CAD/a.stp".into())));
    // A folder with such a name, and a file that is not there.
    assert_eq!(split(&folder.path().join("old.zip/sub")), None);
    assert_eq!(split(&folder.path().join("gone.zip/a")), None);
    assert_eq!(split(folder.path()), None);
    assert!(may_be_inside(&archive.join("a")) && !may_be_inside(&archive));
}

#[test]
fn lists_one_folder_after_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.zip");
    make(
        &archive,
        &[
            ("read me.txt", "12345"),
            ("CAD/pump.stp", "1"),
            ("CAD/Parts/bolt.stp", "22"),
            ("CAD.txt", ""),
            ("empty/", ""),
            ("old\\plan.dxf", "333"),
            ("../evil.txt", "x"),
            (".hidden", ""),
            ("Gärten/ä.txt", "4"),
        ],
    );
    let wanted = [(".hidden", false), ("CAD", true), ("CAD.txt", false), ("Gärten", true), ("empty", true), ("old", true), ("read me.txt", false)];
    assert_eq!(names(list(&archive, "").unwrap()), wanted.map(|(name, is_folder)| (name.to_owned(), is_folder)));
    assert_eq!(names(list(&archive, "CAD").unwrap()), [("Parts".to_owned(), true), ("pump.stp".to_owned(), false)]);
    assert_eq!(names(list(&archive, "cad/parts/").unwrap()), [("bolt.stp".to_owned(), false)]);
    assert_eq!(names(list(&archive, "old").unwrap()), [("plan.dxf".to_owned(), false)]);
    assert!(list(&archive, "empty").unwrap().is_empty());
    assert!(list(&archive, "gone").unwrap_err().contains("not in the archive"));
    assert!(list(&archive, "read me.txt").unwrap_err().contains("not a folder"));
    let items = list(&archive, "").unwrap();
    let of = |name: &str| items.iter().find(|item| item.name == name).unwrap();
    assert_eq!((of("read me.txt").size, of("CAD").size, of(".hidden").flags), (5, 0, item::HIDDEN));
}

#[test]
fn a_new_version_of_an_archive_is_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.zip");
    make(&archive, &[("a.txt", "a")]);
    assert_eq!(names(list(&archive, "").unwrap()).len(), 1);
    make(&archive, &[("a.txt", "a"), ("b.txt", "b")]);
    assert_eq!(names(list(&archive, "").unwrap()).len(), 2);
}

#[test]
fn says_what_is_no_archive() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.zip");
    fs::write(&path, "no archive").unwrap();
    assert!(list(&path, "").unwrap_err().contains("not a ZIP file"));
    assert!(list(&folder.path().join("gone.zip"), "").unwrap_err().contains("not there any more"));
}

#[test]
fn extracts_what_is_wanted() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.zip");
    make(&archive, &[("a.txt", "a"), ("CAD/pump.stp", "pump"), ("CAD/Parts/bolt.stp", "bolt"), ("CAD/empty/", ""), ("other/a.txt", "another a")]);
    let target = folder.path().join("some");
    fs::create_dir(&target).unwrap();
    let wanted = strings(&["CAD/Parts", "a.txt", "other/a.txt"]);
    assert_eq!(count(&archive, &wanted), Ok((3, 14)));
    let counter = Counter::new(u64::MAX);
    extract(&archive, &wanted, &target, &counter).unwrap();
    assert_eq!(counter.seen(), (3, 14));
    assert_eq!(tree(&target), ["Parts", "Parts/bolt.stp", "a (2).txt", "a.txt"]);
    assert_eq!(fs::read_to_string(target.join("Parts/bolt.stp")).unwrap(), "bolt");

    let target = folder.path().join("all");
    fs::create_dir(&target).unwrap();
    extract(&archive, &[], &target, &Counter::new(u64::MAX)).unwrap();
    assert_eq!(tree(&target), ["CAD", "CAD/Parts", "CAD/Parts/bolt.stp", "CAD/empty", "CAD/pump.stp", "a.txt", "other", "other/a.txt"]);
    assert!(extract(&archive, &strings(&["gone"]), &target, &Counter::new(u64::MAX)).is_err());
}

#[test]
fn nothing_is_written_outside_of_the_target() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.zip");
    let mut writer = ZipWriter::new(File::create(&archive).unwrap());
    for name in ["../evil.txt", "..\\evil.txt", "sub/../../evil.txt", "/evil.txt", "C:\\evil.txt", "good.txt"] {
        writer.start_file(name, SimpleFileOptions::default()).unwrap();
        writer.write_all(b"x").unwrap();
    }
    writer.add_symlink("link", "../", SimpleFileOptions::default()).unwrap();
    writer.finish().unwrap();
    let target = folder.path().join("sub").join("target");
    fs::create_dir_all(&target).unwrap();
    extract(&archive, &[], &target, &Counter::new(u64::MAX)).unwrap();
    assert_eq!(tree(folder.path()), ["a.zip", "sub", "sub/target", "sub/target/good.txt"]);
    assert!(extract(&archive, &strings(&["../evil.txt"]), &target, &Counter::new(u64::MAX)).is_err());
}

#[test]
fn many_files_come_out_whole() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.zip");
    let files: Vec<(String, String)> = (0..500).map(|i| (format!("{}/{i}.txt", i % 7), format!("text of {i} ").repeat(i))).collect();
    make(&archive, &files.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect::<Vec<_>>());
    let target = folder.path().join("out");
    fs::create_dir(&target).unwrap();
    let counter = Counter::new(u64::MAX);
    extract(&archive, &[], &target, &counter).unwrap();
    assert_eq!(Ok(counter.seen()), count(&archive, &[]));
    for (name, text) in &files {
        assert_eq!(&fs::read_to_string(target.join(name)).unwrap(), text, "{name}");
    }
}

/// Changes bytes of the first file in the list at the end of an archive.
fn change(path: &Path, skip: usize, bytes: &[u8]) {
    let mut all = fs::read(path).unwrap();
    let at = all.windows(4).position(|four| four == b"PK\x01\x02").unwrap() + skip;
    all[at..at + bytes.len()].copy_from_slice(bytes);
    fs::write(path, all).unwrap();
}

#[test]
fn bad_archives_leave_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    let text = "text ".repeat(1000);
    // Where the flags, the checksum and the size are.
    let cases: [(&str, usize, &[u8], &str); 4] = [
        ("locked.zip", 8, &[1, 0], "password"),
        ("wrong.zip", 16, &[1, 2, 3, 4], "could not be read"),
        ("bomb.zip", 24, &[9, 0, 0, 0], "larger than"),
        ("short.zip", 24, &[0, 0, 1, 0], "damaged"),
    ];
    for (name, skip, bytes, problem) in cases {
        let archive = folder.path().join(name);
        make(&archive, &[("a.txt", &text)]);
        change(&archive, skip, bytes);
        let target = folder.path().join(format!("{name} out"));
        fs::create_dir(&target).unwrap();
        let error = extract(&archive, &[], &target, &Counter::new(u64::MAX)).unwrap_err();
        assert!(error.contains(problem), "{name}: {error}");
        assert!(tree(&target).is_empty(), "{name}");
    }
}

#[test]
fn packs_and_reads_it_again() {
    let folder = tempfile::tempdir().unwrap();
    let job = folder.path().join("Job");
    fs::create_dir_all(job.join("sub/empty")).unwrap();
    fs::write(job.join("plan ä.txt"), "plan ".repeat(1000)).unwrap();
    fs::write(job.join("sub/photo.jpg"), "photo ".repeat(1000)).unwrap();
    fs::write(folder.path().join("b.txt"), "b").unwrap();
    // In summer and with an odd second.
    let time = 1_720_000_001_000;
    File::options().write(true).open(job.join("plan ä.txt")).unwrap().set_modified(UNIX_EPOCH + Duration::from_millis(time)).unwrap();
    // It is made in a folder that is packed.
    let target = job.join("new.zip");
    let counter = Counter::new(u64::MAX);
    pack(&[job.clone(), folder.path().join("b.txt")], &target, &counter).unwrap();
    assert_eq!(counter.seen(), (3, 11_001));
    assert_eq!(tree(&job), ["new.zip", "plan ä.txt", "sub", "sub/empty", "sub/photo.jpg"]);
    assert_eq!(names(list(&target, "").unwrap()), [("Job".to_owned(), true), ("b.txt".to_owned(), false)]);
    let plan = list(&target, "Job").unwrap().into_iter().find(|item| item.name == "plan ä.txt").unwrap();
    assert_eq!((plan.size, plan.modified), (5000, time));

    let mut archive = ZipArchive::new(File::open(&target).unwrap()).unwrap();
    assert_eq!(archive.by_name("Job/sub/photo.jpg").unwrap().compression(), CompressionMethod::Stored);
    assert!(archive.by_name("Job/plan ä.txt").unwrap().compressed_size() < 500);

    let out = folder.path().join("out");
    fs::create_dir(&out).unwrap();
    extract(&target, &[], &out, &Counter::new(u64::MAX)).unwrap();
    assert_eq!(tree(&out), ["Job", "Job/plan ä.txt", "Job/sub", "Job/sub/empty", "Job/sub/photo.jpg", "b.txt"]);
    let about = fs::metadata(out.join("Job/plan ä.txt")).unwrap();
    assert_eq!(about.modified().unwrap(), UNIX_EPOCH + Duration::from_millis(time));
}

#[test]
fn what_ends_early_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("large.bin");
    fs::write(&source, vec![7; 3 << 20]).unwrap();
    let target = folder.path().join("a.zip");
    pack(&[source.clone()], &target, &Counter::new(1)).unwrap();
    assert_eq!(tree(folder.path()), ["large.bin"]);
    assert!(pack(&[source.clone(), folder.path().join("gone")], &target, &Counter::new(u64::MAX)).is_err());
    assert_eq!(tree(folder.path()), ["large.bin"]);

    pack(&[source], &target, &Counter::new(u64::MAX)).unwrap();
    let out = folder.path().join("out");
    fs::create_dir(&out).unwrap();
    extract(&target, &[], &out, &Counter::new(1)).unwrap();
    assert!(tree(&out).is_empty());
}

#[test]
fn never_packs_over_a_file() {
    let folder = tempfile::tempdir().unwrap();
    let (source, target) = (folder.path().join("a.txt"), folder.path().join("a.zip"));
    fs::write(&source, "a").unwrap();
    fs::write(&target, "mine").unwrap();
    assert!(pack(&[source], &target, &Counter::new(u64::MAX)).unwrap_err().contains("there already"));
    assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
    assert_eq!(tree(folder.path()), ["a.txt", "a.zip"]);
}

#[test]
fn gives_files_inside_a_real_path() {
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path().join("place");
    let archive = folder.path().join("a.zip");
    make(
        &archive,
        &[("read me.txt", "text"), ("CAD/pump.SLDASM", "assembly"), ("CAD/bolt.sldprt", "bolt"), ("CAD/old/nut.sldprt", "nut"), ("x.txt", "x")],
    );
    let plain = folder.path().join("plain.txt");
    assert_eq!(real_in(&place, &plain).unwrap(), plain);
    assert_eq!(real_in(&place, &archive).unwrap(), archive);

    // Several at once get the same file.
    let wanted = archive.join("read me.txt");
    let found: Vec<PathBuf> = std::thread::scope(|scope| {
        let asked: Vec<_> = (0..8).map(|_| scope.spawn(|| real_in(&place, &wanted).unwrap())).collect();
        asked.into_iter().map(|one| one.join().unwrap()).collect()
    });
    assert!(found.iter().all(|path| path == &found[0]) && found[0].ends_with("read me.txt"));
    assert_eq!(fs::read_to_string(&found[0]).unwrap(), "text");
    let unpacked = found[0].parent().unwrap();
    assert_eq!(tree(unpacked), ["read me.txt"]);

    // An assembly brings what is beside it.
    let assembly = real_in(&place, &archive.join("CAD").join("pump.SLDASM")).unwrap();
    assert_eq!(fs::read_to_string(&assembly).unwrap(), "assembly");
    assert_eq!(tree(unpacked), ["CAD", "CAD/bolt.sldprt", "CAD/pump.SLDASM", "read me.txt"]);

    assert!(real_in(&place, &archive.join("CAD")).unwrap_err().contains("folder"));
    assert!(real_in(&place, &archive.join("gone.txt")).is_err());
    assert!(real_in(&place, &archive.join("..").join("plain.txt")).is_err());

    tidy_in(&place, LONGEST_KEPT);
    assert!(assembly.exists());
    tidy_in(&place, Duration::ZERO);
    assert!(tree(&place).is_empty());
}

// ── 7z ─────────────────────────────────────────────────────────────────────

/// A number as 7z writes it: the first byte tells how many follow.
fn number(value: usize) -> Vec<u8> {
    match value {
        0..0x80 => vec![value as u8],
        0x80..0x4000 => vec![0x80 | (value >> 8) as u8, value as u8],
        _ => panic!("too large for a test"),
    }
}

fn checksum(bytes: &[u8]) -> [u8; 4] {
    let mut sum = flate2::Crc::new();
    sum.update(bytes);
    sum.sum().to_le_bytes()
}

/// One bit for each, from the highest on.
fn bits(all: &[bool]) -> Vec<u8> {
    all.chunks(8).map(|eight| eight.iter().enumerate().fold(0, |byte, (at, is_set)| byte | (u8::from(*is_set) << (7 - at)))).collect()
}

/// When all files in the 7z archives here were changed, in milliseconds since 1970.
const CHANGED: u64 = 1_720_000_001_000;

/// A 7z archive from the description of the format. Each block holds files with names and contents, without packing them;
/// what is empty comes after them, and is a folder if its name ends with `/`. `method` is the one that the blocks name.
fn seven(blocks: &[&[(&str, &str)]], empty: &[&str], method: &[u8]) -> Vec<u8> {
    let contents: Vec<String> = blocks.iter().map(|files| files.iter().map(|(_, text)| *text).collect()).collect();
    let files: Vec<(&str, &str)> = blocks.iter().flat_map(|files| files.iter().copied()).collect();
    let mut head: Vec<u8> = vec![0x01, 0x04];
    // Where the blocks are, and how long.
    head.extend([0x06, 0x00]);
    head.extend(number(blocks.len()));
    head.push(0x09);
    contents.iter().for_each(|content| head.extend(number(content.len())));
    head.push(0x00);
    // How they are packed: one method each.
    head.extend([0x07, 0x0B]);
    head.extend(number(blocks.len()));
    head.push(0x00);
    for _ in blocks {
        head.extend([0x01, method.len() as u8]);
        head.extend(method);
    }
    head.push(0x0C);
    contents.iter().for_each(|content| head.extend(number(content.len())));
    head.push(0x00);
    // The files in them. The size of the last one in each block follows from the others.
    head.extend([0x08, 0x0D]);
    blocks.iter().for_each(|files| head.extend(number(files.len())));
    head.push(0x09);
    blocks.iter().flat_map(|files| &files[..files.len() - 1]).for_each(|(_, text)| head.extend(number(text.len())));
    head.extend([0x0A, 0x01]);
    files.iter().for_each(|(_, text)| head.extend(checksum(text.as_bytes())));
    head.extend([0x00, 0x00]);
    // What is known of the files.
    let count = files.len() + empty.len();
    head.push(0x05);
    head.extend(number(count));
    let mut property = |id: u8, data: Vec<u8>| {
        head.push(id);
        head.extend(number(data.len()));
        head.extend(data);
    };
    if !empty.is_empty() {
        property(0x0E, bits(&(0..count).map(|at| at >= files.len()).collect::<Vec<_>>()));
        property(0x0F, bits(&empty.iter().map(|name| !name.ends_with('/')).collect::<Vec<_>>()));
    }
    let names = files.iter().map(|(name, _)| *name).chain(empty.iter().map(|name| name.trim_end_matches('/')));
    let letters = names.flat_map(|name| name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
    property(0x11, std::iter::once(0).chain(letters).collect());
    let time = (CHANGED * 10_000 + 116_444_736_000_000_000).to_le_bytes();
    property(0x14, [1, 0].into_iter().chain((0..count).flat_map(|_| time)).collect());
    head.extend([0x00, 0x00]);

    let content: String = contents.concat();
    let mut start = (content.len() as u64).to_le_bytes().to_vec();
    start.extend((head.len() as u64).to_le_bytes());
    start.extend(checksum(&head));
    let mut all = b"7z\xBC\xAF\x27\x1C\x00\x04".to_vec();
    all.extend(checksum(&start));
    all.extend(start);
    all.extend(content.into_bytes());
    all.extend(head);
    all
}

const COPY: &[u8] = &[0x00];

#[test]
fn opens_a_7z_like_a_folder() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("Job.7z");
    let many = "many words ".repeat(200);
    let blocks: [&[(&str, &str)]; 2] =
        [&[("CAD/pump.SLDASM", "assembly"), ("CAD/bolt.sldprt", &many), ("CAD/nut.sldprt", "nut"), ("../evil.txt", "x")], &[("ä.txt", "alone")]];
    fs::write(&archive, seven(&blocks, &["none.txt", "empty/"], COPY)).unwrap();
    assert_eq!(split(&archive.join("CAD/nut.sldprt")), Some((archive.clone(), "CAD/nut.sldprt".into())));
    let top = [("CAD", true), ("empty", true), ("none.txt", false), ("ä.txt", false)];
    assert_eq!(names(list(&archive, "").unwrap()), top.map(|(name, is_folder)| (name.to_owned(), is_folder)));
    let bolt = list(&archive, "CAD").unwrap().into_iter().find(|item| item.name == "bolt.sldprt").unwrap();
    assert_eq!((bolt.size, bolt.modified), (2200, CHANGED));

    let target = folder.path().join("some");
    fs::create_dir(&target).unwrap();
    let wanted = strings(&["CAD/nut.sldprt", "ä.txt", "none.txt"]);
    assert_eq!(count(&archive, &wanted), Ok((3, 8)));
    let counter = Counter::new(u64::MAX);
    extract(&archive, &wanted, &target, &counter).unwrap();
    assert_eq!((counter.seen(), tree(&target)), ((3, 8), strings(&["none.txt", "nut.sldprt", "ä.txt"])));
    assert_eq!(fs::read_to_string(target.join("nut.sldprt")).unwrap(), "nut");
    assert_eq!(fs::metadata(target.join("ä.txt")).unwrap().modified().unwrap(), UNIX_EPOCH + Duration::from_millis(CHANGED));

    let target = folder.path().join("all");
    fs::create_dir(&target).unwrap();
    extract(&archive, &[], &target, &Counter::new(u64::MAX)).unwrap();
    assert_eq!(tree(&target), ["CAD", "CAD/bolt.sldprt", "CAD/nut.sldprt", "CAD/pump.SLDASM", "empty", "none.txt", "ä.txt"]);
    assert_eq!(fs::read_to_string(target.join("CAD/bolt.sldprt")).unwrap(), many);

    let assembly = real_in(&folder.path().join("place"), &archive.join("CAD").join("pump.SLDASM")).unwrap();
    assert_eq!(fs::read_to_string(&assembly).unwrap(), "assembly");
    assert_eq!(tree(assembly.parent().unwrap()), ["bolt.sldprt", "nut.sldprt", "pump.SLDASM"]);
}

#[test]
fn bad_7z_archives_leave_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    let blocks: [&[(&str, &str)]; 1] = [&[("a.txt", "first"), ("b.txt", "second")]];
    let mut changed = seven(&blocks, &[], COPY);
    // The first letter of the second file.
    changed[32 + 5] = b'S';
    let mut short = seven(&blocks, &[], COPY);
    short.truncate(60);
    let cases: [(&str, Vec<u8>, &str); 4] = [
        ("changed.7z", changed, "damaged"),
        ("short.7z", short, "not a 7z file"),
        ("locked.7z", seven(&blocks, &[], &[0x06, 0xF1, 0x07, 0x01]), "password"),
        ("new.7z", seven(&blocks, &[], &[0x04, 0xF7, 0x11, 0x7F]), "does not know"),
    ];
    for (name, bytes, problem) in cases {
        let archive = folder.path().join(name);
        fs::write(&archive, bytes).unwrap();
        let target = folder.path().join(format!("{name} out"));
        fs::create_dir(&target).unwrap();
        let error = extract(&archive, &strings(&["b.txt"]), &target, &Counter::new(u64::MAX)).unwrap_err();
        assert!(error.contains(problem), "{name}: {error}");
        assert!(tree(&target).is_empty(), "{name}");
    }
    let target = folder.path().join("b.7z");
    assert!(pack(&[folder.path().join("new.7z")], &target, &Counter::new(u64::MAX)).unwrap_err().contains(".tar.gz"));
    assert!(!target.exists());
}

// ── TAR ────────────────────────────────────────────────────────────────────

/// A TAR archive, packed if its name says so. Names are written as they are, also bad ones. One that ends with `/` is a folder.
fn make_tar(path: &Path, files: &[(&str, EntryType, &str)]) {
    let mut archive = Builder::new(Vec::new());
    for (name, kind, text) in files {
        let mut header = Header::new_gnu();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(*kind);
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(1_720_000_001);
        header.set_cksum();
        archive.append(&header, text.as_bytes()).unwrap();
    }
    write_tar(path, archive.into_inner().unwrap());
}

fn write_tar(path: &Path, bytes: Vec<u8>) {
    if paths::kind_of(&last_piece(path)) == Some(Kind::TarGz) {
        let mut packed = GzEncoder::new(File::create(path).unwrap(), Compression::fast());
        packed.write_all(&bytes).unwrap();
        packed.finish().unwrap();
    } else {
        fs::write(path, bytes).unwrap();
    }
}

#[test]
fn opens_tar_files_like_folders() {
    let folder = tempfile::tempdir().unwrap();
    let many = "many words ".repeat(5000);
    for name in ["Job.tar", "Job.tar.gz", "Job.TGZ"] {
        let archive = folder.path().join(name);
        let file = EntryType::Regular;
        make_tar(
            &archive,
            &[
                ("./", EntryType::Directory, ""),
                ("./CAD/pump.SLDASM", file, "assembly"),
                ("./CAD/bolt.sldprt", file, &many),
                ("empty/", EntryType::Directory, ""),
                ("a.txt", file, "old"),
                ("../evil.txt", file, "x"),
                ("/evil.txt", file, "x"),
                ("link", EntryType::Symlink, ""),
                ("pipe", EntryType::Fifo, ""),
                ("a.txt", file, "newer"),
            ],
        );
        let top = [("CAD", true), ("a.txt", false), ("empty", true), ("link", false)];
        assert_eq!(names(list(&archive, "").unwrap()), top.map(|(name, is_folder)| (name.to_owned(), is_folder)), "{name}");
        let bolt = list(&archive, "CAD").unwrap().into_iter().find(|item| item.name == "bolt.sldprt").unwrap();
        assert_eq!((bolt.size, bolt.modified), (55_000, CHANGED));
        assert_eq!(count(&archive, &strings(&["CAD", "CAD/bolt.sldprt"])), Ok((2, 55_008)));

        let target = folder.path().join(format!("{name} out")).join("target");
        fs::create_dir_all(&target).unwrap();
        let counter = Counter::new(u64::MAX);
        extract(&archive, &[], &target, &counter).unwrap();
        assert_eq!(counter.seen(), (3, 55_013));
        assert_eq!(
            tree(target.parent().unwrap()),
            ["target", "target/CAD", "target/CAD/bolt.sldprt", "target/CAD/pump.SLDASM", "target/a.txt", "target/empty"]
        );
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "newer");
        assert_eq!(fs::read_to_string(target.join("CAD/bolt.sldprt")).unwrap(), many);

        let assembly = real_in(&folder.path().join("place"), &archive.join("CAD").join("pump.SLDASM")).unwrap();
        assert_eq!(fs::read_to_string(&assembly).unwrap(), "assembly");
        assert_eq!(tree(assembly.parent().unwrap()), ["bolt.sldprt", "pump.SLDASM"]);

        // It ends early.
        let target = folder.path().join(format!("{name} early"));
        fs::create_dir(&target).unwrap();
        extract(&archive, &strings(&["CAD/bolt.sldprt"]), &target, &Counter::new(0)).unwrap();
        assert!(tree(&target).is_empty(), "{name}");
    }
}

#[test]
fn bad_tar_files_leave_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    let whole = folder.path().join("whole.tar");
    make_tar(&whole, &[("a.txt", EntryType::Regular, &"text ".repeat(1000))]);
    let bytes = fs::read(&whole).unwrap();
    let packed = folder.path().join("whole.tgz");
    write_tar(&packed, bytes.clone());
    let packed = fs::read(packed).unwrap();
    let cases: [(&str, &[u8], &str); 5] = [
        ("short.tar", &bytes[..2000], "damaged"),
        ("none.tar", &[b'x'; 2000], "not a TAR file"),
        ("short.tar.gz", &packed[..packed.len() / 2], "damaged"),
        ("none.tgz", b"no archive", "not a TAR.GZ file"),
        ("plain.tgz", &bytes, "not a TAR.GZ file"),
    ];
    for (name, bytes, problem) in cases {
        let archive = folder.path().join(name);
        fs::write(&archive, bytes).unwrap();
        let target = folder.path().join(format!("{name} out"));
        fs::create_dir(&target).unwrap();
        let error = extract(&archive, &[], &target, &Counter::new(u64::MAX)).unwrap_err();
        assert!(error.contains(problem), "{name}: {error}");
        assert!(tree(&target).is_empty(), "{name}");
    }
}

#[test]
fn a_name_without_end_is_not_read() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("a.tar.gz");
    make_tar(&archive, &[("long", EntryType::GNULongName, &"a".repeat(5 << 20)), ("a.txt", EntryType::Regular, "a")]);
    assert!(list(&archive, "").unwrap_err().contains("too large"));
}

#[test]
fn many_files_come_out_of_a_tar() {
    let folder = tempfile::tempdir().unwrap();
    let files: Vec<(String, String)> = (0..300).map(|i| (format!("{}/{i}.txt", i % 7), format!("text of {i} ").repeat(i))).collect();
    let listed: Vec<(&str, EntryType, &str)> = files.iter().map(|(name, text)| (name.as_str(), EntryType::Regular, text.as_str())).collect();
    for name in ["a.tar", "a.tgz"] {
        let archive = folder.path().join(name);
        make_tar(&archive, &listed);
        let target = folder.path().join(format!("{name} out"));
        fs::create_dir(&target).unwrap();
        let counter = Counter::new(u64::MAX);
        extract(&archive, &[], &target, &counter).unwrap();
        assert_eq!(Ok(counter.seen()), count(&archive, &[]));
        for (name, text) in &files {
            assert_eq!(&fs::read_to_string(target.join(name)).unwrap(), text, "{name}");
        }
    }
}

#[test]
fn packs_tar_files_and_reads_them_again() {
    let folder = tempfile::tempdir().unwrap();
    let job = folder.path().join("Job");
    let long = "a folder with a name that is rather long";
    let deep = format!("{long}/{long}/{long}");
    fs::create_dir_all(job.join(&deep)).unwrap();
    fs::create_dir(job.join("empty")).unwrap();
    fs::write(job.join("plan ä.txt"), "plan ".repeat(1000)).unwrap();
    fs::write(job.join(&deep).join("b.txt"), "b").unwrap();
    fs::write(job.join("none.txt"), "").unwrap();
    File::options().write(true).open(job.join("plan ä.txt")).unwrap().set_modified(UNIX_EPOCH + Duration::from_millis(CHANGED)).unwrap();
    for name in ["new.tar.gz", "new.tgz", "new.tar"] {
        let target = folder.path().join(name);
        let counter = Counter::new(u64::MAX);
        pack(&[job.clone()], &target, &counter).unwrap();
        assert_eq!(counter.seen(), (3, 5001));
        let plan = list(&target, "Job").unwrap().into_iter().find(|item| item.name == "plan ä.txt").unwrap();
        assert_eq!((plan.size, plan.modified), (5000, CHANGED));
        let out = folder.path().join(format!("{name} out"));
        fs::create_dir(&out).unwrap();
        extract(&target, &strings(&["Job"]), &out, &Counter::new(u64::MAX)).unwrap();
        assert_eq!(tree(&out.join("Job")), tree(&job));
        assert_eq!(fs::read_to_string(out.join("Job/plan ä.txt")).unwrap(), "plan ".repeat(1000));
        assert_eq!(fs::read_to_string(out.join("Job").join(&deep).join("b.txt")).unwrap(), "b");
        assert!(fs::metadata(&target).unwrap().len() < 4000 || name == "new.tar");
    }
    // A name that is only for now does not say the kind.
    let target = folder.path().join("~new.part");
    pack_as("new.tgz", &[job.clone()], &target, &Counter::new(u64::MAX)).unwrap();
    assert_eq!(fs::read(&target).unwrap()[..2], [0x1F, 0x8B]);
    let before = tree(folder.path()).len();
    pack(&[job], &folder.path().join("early.tgz"), &Counter::new(1)).unwrap();
    assert_eq!(tree(folder.path()).len(), before);
}

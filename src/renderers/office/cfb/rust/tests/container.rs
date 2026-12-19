use std::borrow::Cow;

use uniview_cfb::{is_compound_file, CompoundFile, EntryKind, Error, Kind, Writer, ROOT};

fn pattern(length: usize, seed: usize) -> Vec<u8> {
    (0..length).map(|i| (i * 31 + i / 251 + seed) as u8).collect()
}

fn sample() -> Writer {
    Writer::new()
        .stream("Small", &pattern(100, 1))
        .stream("Large", &pattern(20_000, 2))
        .stream("Empty", &[])
        .stream("Folder/Deep/Ünï", &pattern(4095, 3))
        .stream("Folder/Exactly", &pattern(4096, 4))
        .storage("Nothing in here")
}

#[test]
fn reads_streams_of_both_versions() {
    for file in [sample().finish(), sample().version_4().finish()] {
        assert!(is_compound_file(&file));
        let cfb = CompoundFile::open(file).unwrap();
        assert_eq!(&*cfb.read("Small").unwrap(), pattern(100, 1));
        assert_eq!(&*cfb.read("LARGE").unwrap(), pattern(20_000, 2));
        assert!(cfb.read("Empty").unwrap().is_empty());
        assert_eq!(&*cfb.read("Folder/Deep/ÜNÏ").unwrap(), pattern(4095, 3));
        assert_eq!(&*cfb.read("/Folder/Exactly").unwrap(), pattern(4096, 4));
        assert_eq!(cfb.read("Folder/Nope").unwrap_err(), Error::Missing("Folder/Nope".into()));
        let names: Vec<_> = cfb.children(ROOT).map(|(_, e)| e.name.as_str()).collect();
        assert_eq!(names, ["Empty", "Large", "Small", "Folder", "Nothing in here"]);
        let empty = cfb.find("Nothing in here").unwrap();
        assert_eq!(cfb.entry(empty).unwrap().kind, EntryKind::Storage);
        assert!(cfb.read_entry(empty).is_empty());
        assert_eq!(cfb.children(empty).count(), 0);
    }
}

#[test]
fn streams_in_one_piece_are_not_copied() {
    let cfb = CompoundFile::open(sample().finish()).unwrap();
    assert!(matches!(cfb.read("Large").unwrap(), Cow::Borrowed(_)));
}

#[test]
fn reads_parts_of_streams() {
    let cfb = CompoundFile::open(sample().finish()).unwrap();
    for (name, whole) in [("Small", pattern(100, 1)), ("Large", pattern(20_000, 2))] {
        let id = cfb.find(name).unwrap();
        for (offset, length) in [(0, 10), (60, 10), (63, 1), (500, 600), (19_990, 50), (99, 1), (100, 1), (30_000, 5)] {
            let end = (offset + length).min(whole.len());
            let expected = whole.get(offset..end).unwrap_or(&[]);
            assert_eq!(&*cfb.read_range(id, offset, length), expected, "{name} {offset}+{length}");
        }
        assert_eq!(cfb.read_range(id, usize::MAX, usize::MAX).len(), 0);
    }
}

#[test]
fn a_large_file_lists_its_tables_in_further_sectors() {
    // Over 109 tables of 128 sectors: about 7 MB.
    let big = pattern(9 << 20, 5);
    let cfb = CompoundFile::open(Writer::new().stream("Big", &big).stream("After", b"x").finish()).unwrap();
    assert!(*cfb.read("Big").unwrap() == big);
    assert_eq!(&*cfb.read("After").unwrap(), b"x");
}

#[test]
fn many_entries() {
    let mut writer = Writer::new();
    for i in 0..1000 {
        writer = writer.stream(&format!("Store/Entry {i}"), format!("value {i}").as_bytes());
    }
    let cfb = CompoundFile::open(writer.finish()).unwrap();
    assert_eq!(&*cfb.read("store/entry 999").unwrap(), b"value 999");
    assert_eq!(cfb.children(cfb.find("Store").unwrap()).count(), 1000);
}

#[test]
fn refuses_what_is_not_a_compound_file() {
    let file = sample().finish();
    for (data, word) in [(&b""[..], "empty"), (b"PK\x03\x04 a zip", "not an Office"), (&file[..300], "cut off")] {
        let error = CompoundFile::open(data).err().unwrap().to_string();
        assert!(error.starts_with("[damaged] ") && error.contains(word), "{error}");
    }
}

#[test]
fn a_file_cut_off_gives_what_is_left() {
    let file = Writer::new().stream("A", &pattern(9000, 1)).finish();
    for length in (512..file.len()).step_by(97) {
        if let Ok(cfb) = CompoundFile::open(&file[..length]) {
            let read = cfb.read("A").map(|bytes| bytes.into_owned()).unwrap_or_default();
            assert!(pattern(9000, 1).starts_with(&read[..]));
        }
    }
}

/// Where the directory entry of a name starts.
fn entry_of(file: &[u8], name: &str) -> usize {
    let wanted: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    file.windows(wanted.len()).position(|window| window == wanted).unwrap()
}

#[test]
fn survives_loops_in_the_chains_and_the_tree() {
    let file = sample().finish();
    let small = entry_of(&file, "Small");
    let id = (small - entry_of(&file, "Root Entry")) as u32 / 128;
    let mut looped = file.clone();
    // "Small" points at itself on both sides.
    looped[small + 68..small + 72].copy_from_slice(&id.to_le_bytes());
    looped[small + 72..small + 76].copy_from_slice(&id.to_le_bytes());
    let cfb = CompoundFile::open(looped).unwrap();
    assert_eq!(&*cfb.read("Small").unwrap(), pattern(100, 1));

    // Every table entry points at the first sector.
    let mut looped = file.clone();
    let table = u32::from_le_bytes(file[76..80].try_into().unwrap()) as usize;
    looped[(table + 1) * 512..(table + 2) * 512].fill(0);
    let cfb = CompoundFile::open(looped).unwrap();
    assert_eq!(cfb.read("Large").unwrap().len(), 20_000);
}

#[test]
fn a_cut_tree_still_shows_every_stream() {
    let mut file = sample().finish();
    let first_child = entry_of(&file, "Root Entry") + 76;
    file[first_child..first_child + 4].copy_from_slice(&900u32.to_le_bytes());
    let cfb = CompoundFile::open(file).unwrap();
    assert_eq!(&*cfb.read("Large").unwrap(), pattern(20_000, 2));
    assert!(cfb.has("Exactly"));
}

#[test]
fn random_damage_never_panics() {
    let file = sample().finish();
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    for _ in 0..4000 {
        let mut damaged = file.clone();
        for _ in 0..1 + random() % 12 {
            // Often in the header, where it hurts.
            let at = if random() % 2 == 0 { random() % 512 } else { random() % damaged.len() };
            damaged[at] = random() as u8;
        }
        if random() % 2 == 0 {
            damaged.truncate(random() % damaged.len());
        }
        let Ok(cfb) = CompoundFile::open(damaged) else { continue };
        let _ = Kind::of(&cfb);
        let mut open = vec![ROOT];
        while let Some(id) = open.pop() {
            for (child, entry) in cfb.children(id) {
                assert!(cfb.read_entry(child).len() as u64 <= entry.size);
                open.push(child);
            }
        }
    }
}

#[test]
fn tells_the_kind_of_file() {
    let kind = |names: &[&str]| {
        let writer = names.iter().fold(Writer::new(), |w, name| w.stream(name, b"x"));
        Kind::of(&CompoundFile::open(writer.finish()).unwrap())
    };
    assert_eq!(kind(&["Workbook"]), Kind::Excel);
    assert_eq!(kind(&["Book"]), Kind::ExcelOld);
    assert_eq!(kind(&["WordDocument", "1Table"]), Kind::Word);
    assert_eq!(kind(&["PowerPoint Document", "Current User"]), Kind::PowerPoint);
    assert_eq!(kind(&["__properties_version1.0"]), Kind::Outlook);
    assert_eq!(kind(&["EncryptedPackage", "EncryptionInfo"]), Kind::Protected);
    assert_eq!(kind(&["EncryptedPackage", "\u{6}DataSpaces/Version"]), Kind::RightsManaged);
    assert_eq!(kind(&["Folder/Workbook"]), Kind::Unknown);
}

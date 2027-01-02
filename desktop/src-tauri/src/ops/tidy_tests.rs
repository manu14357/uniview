use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use super::past::{Past, Tagging};
use super::testing::{add, listing, tree, FakeBin, FakeHost};
use super::tidy::{prepare, Asked, Deed, Tidy};
use super::files;
use crate::{item, scan};

/// As the page knows it from the list of the folder.
fn seen(path: &Path, deed: Deed) -> Asked {
    let (items, _) = scan::read(&files::shown(files::folder_of(path)), true).unwrap();
    let item = items.iter().find(|item| item.name == files::name_of(path)).unwrap_or_else(|| panic!("{path:?} is not there"));
    Asked { path: files::shown(path), size: item.size, modified: item.modified, is_folder: item.flags & item::FOLDER != 0, deed }
}

fn at(root: &Path, name: &str) -> PathBuf {
    name.split('/').fold(root.to_path_buf(), |path, piece| path.join(piece))
}

/// `a > b/c` moves, `a > bin` deletes, `a # red` gives a tag.
fn steps(root: &Path, words: &[&str]) -> Vec<Asked> {
    words
        .iter()
        .map(|line| match line.split_once(" > ") {
            Some((from, "bin")) => seen(&at(root, from), Deed::Trash),
            Some((from, to)) => seen(&at(root, from), Deed::Move { to: files::shown(&at(root, to)) }),
            None => {
                let (from, tag) = line.split_once(" # ").unwrap();
                seen(&at(root, from), Deed::Tag { tag: tag.into() })
            }
        })
        .collect()
}

fn tidy(root: &Path, words: &[&str]) -> Tidy {
    prepare(root, steps(root, words), false).unwrap()
}

/// Does it and keeps the way back. Gives what went wrong.
fn done(tidy: &Tidy, past: &Past, bin: &FakeBin) -> Vec<String> {
    let host = FakeHost::new();
    let (_, step) = tidy.run(&host, bin);
    past.add(tidy.label(), step);
    host.problems()
}

const MANY: &[(&str, &str)] = &[
    ("a.pdf", "1"),
    ("b.PDF", "2"),
    ("old.exe", "3"),
    ("photo.jpg", "4"),
    ("plan", "5"),
    ("Documents/a.pdf", "another"),
    ("project/x/y.txt", "6"),
    ("empty/", ""),
];

#[test]
fn undo_puts_back_exactly_what_was_there() {
    for never_renames in [false, true] {
        let (_kept, root) = tree(MANY);
        let before = listing(&root);
        let (bin, past) = (FakeBin::new(), Past::default());
        let mut tidy = tidy(&root, &["a.pdf > Documents/a.pdf", "b.PDF > Documents/2026/b.PDF", "old.exe > bin", "photo.jpg > Pictures/2026-01/photo.jpg", "plan # red", "project > Folders/project", "empty > Folders/empty"]);
        tidy.never_renames = never_renames;
        assert_eq!(done(&tidy, &past, &bin), Vec::<String>::new());
        let after = [
            "Documents/",
            "Documents/2026/",
            "Documents/2026/b.PDF=2",
            "Documents/a (2).pdf=1",
            "Documents/a.pdf=another",
            "Folders/",
            "Folders/empty/",
            "Folders/project/",
            "Folders/project/x/",
            "Folders/project/x/y.txt=6",
            "Pictures/",
            "Pictures/2026-01/",
            "Pictures/2026-01/photo.jpg=4",
            "plan=5",
        ];
        assert_eq!(listing(&root), after);
        let name = files::name_of(&root);
        assert_eq!(past.history().undo, Some(format!("Tidy up “{name}”")));
        let red = |is_on| vec![Tagging { path: root.join("plan"), tag: "red".into(), is_on }];
        assert_eq!(past.take_tags(), red(true));
        for _ in 0..2 {
            past.turn(true, &FakeHost::new(), &bin).unwrap();
            assert_eq!(listing(&root), before, "never_renames: {never_renames}");
            assert_eq!((past.history().undo, past.take_tags()), (None, red(false)));
            past.turn(false, &FakeHost::new(), &bin).unwrap();
            assert_eq!(listing(&root), after, "never_renames: {never_renames}");
            assert_eq!(past.take_tags(), red(true));
        }
    }
}

#[test]
fn undo_keeps_a_folder_that_has_something_new() {
    let (_kept, root) = tree(&[("a.pdf", "1")]);
    let (bin, past) = (FakeBin::new(), Past::default());
    done(&tidy(&root, &["a.pdf > Documents/2026/a.pdf"]), &past, &bin);
    add(&root, &[("Documents/mine.txt", "2")]);
    past.turn(true, &FakeHost::new(), &bin).unwrap();
    assert_eq!(listing(&root), ["Documents/", "Documents/mine.txt=2", "a.pdf=1"]);
}

#[test]
fn two_files_to_one_name_stay_two() {
    let (_kept, root) = tree(&[("a/x.txt", "1"), ("b/x.txt", "2"), ("c/x.txt", "3"), ("d/", "")]);
    let (bin, past) = (FakeBin::new(), Past::default());
    let before = listing(&root);
    assert_eq!(done(&tidy(&root, &["a/x.txt > d/x.txt", "b/x.txt > d/x.txt", "c/x.txt > d/x.txt"]), &past, &bin), Vec::<String>::new());
    let mut contents: Vec<String> = fs::read_dir(root.join("d")).unwrap().map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
    contents.sort();
    assert_eq!(contents, ["1", "2", "3"]);
    past.turn(true, &FakeHost::new(), &bin).unwrap();
    assert_eq!(listing(&root), before);
}

#[test]
fn two_folders_are_not_mixed() {
    let (_kept, root) = tree(&[("x/1", "1"), ("d/x/1", "2")]);
    done(&tidy(&root, &["x > d/x"]), &Past::default(), &FakeBin::new());
    assert_eq!(listing(&root), ["d/", "d/x (2)/", "d/x (2)/1=1", "d/x/", "d/x/1=2"]);
}

#[test]
fn leaves_what_was_changed_after_the_preview() {
    let (_kept, root) = tree(&[("size", "1"), ("time", "2"), ("gone", "3"), ("kind", "4"), ("good", "5"), ("full/a", "6")]);
    let long_ago = SystemTime::now() - Duration::from_secs(3_600);
    let set_time = |name: &str, time| {
        let path = root.join(name);
        fs::File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(time)).unwrap();
    };
    set_time("time", long_ago);
    let words = ["size > A/size", "time > B/time", "gone > C/gone", "kind > bin", "good > D/good"];
    let tidy = tidy(&root, &words);
    fs::write(root.join("size"), "longer").unwrap();
    set_time("time", SystemTime::now());
    fs::remove_file(root.join("gone")).unwrap();
    fs::remove_file(root.join("kind")).unwrap();
    fs::create_dir(root.join("kind")).unwrap();
    let past = Past::default();
    let problems = done(&tidy, &past, &FakeBin::new());
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert_eq!(problems.iter().filter(|problem| problem.contains("changed after the preview")).count(), 3, "{problems:?}");
    // And no folder was made for nothing.
    assert_eq!(listing(&root), ["D/", "D/good=5", "full/", "full/a=6", "kind/", "size=longer", "time=2"]);
}

#[test]
fn knows_a_folder_again_that_the_list_showed() {
    let (_kept, root) = tree(&[("f/a", "1"), ("f/g/", "")]);
    fs::write(root.join("f").join("b"), "2").unwrap();
    fs::remove_file(root.join("f").join("a")).unwrap();
    assert_eq!(done(&tidy(&root, &["f > Folders/f"]), &Past::default(), &FakeBin::new()), Vec::<String>::new());
    assert_eq!(listing(&root), ["Folders/", "Folders/f/", "Folders/f/b=2", "Folders/f/g/"]);
}

#[test]
fn renames_in_the_folder() {
    let (_kept, root) = tree(&[("a.txt", "1"), ("B.TXT", "2"), ("c.txt", "3"), ("Sub/", "")]);
    let (bin, past) = (FakeBin::new(), Past::default());
    let before = listing(&root);
    // Only other letters, a new name, one that is taken, and a folder.
    assert_eq!(done(&tidy(&root, &["a.txt > 2026 a.txt", "B.TXT > b.txt", "c.txt > a.txt", "Sub > sub"]), &past, &bin), Vec::<String>::new());
    let after = listing(&root);
    assert!(after.contains(&"2026 a.txt=1".to_string()) && after.contains(&"b.txt=2".to_string()) && after.contains(&"sub/".to_string()), "{after:?}");
    assert_eq!(after.len(), 4);
    past.turn(true, &FakeHost::new(), &bin).unwrap();
    assert_eq!(listing(&root), before);
}

#[test]
fn goes_back_through_names_that_became_free() {
    // Each has the name of the one before it, whoever was quicker.
    for _ in 0..20 {
        let (_kept, root) = tree(&[("1", "a"), ("2", "b"), ("3", "c"), ("4", "d"), ("5", "e")]);
        let (bin, past) = (FakeBin::new(), Past::default());
        let before = listing(&root);
        done(&tidy(&root, &["1 > 0", "2 > 1", "3 > 2", "4 > 3", "5 > 4"]), &past, &bin);
        let after = listing(&root);
        past.turn(true, &FakeHost::new(), &bin).unwrap();
        assert_eq!(listing(&root), before);
        past.turn(false, &FakeHost::new(), &bin).unwrap();
        assert_eq!(listing(&root), after);
    }
}

#[test]
fn a_file_in_the_way_of_a_folder_is_told() {
    let (_kept, root) = tree(&[("Documents", "a file"), ("a.pdf", "1"), ("b.jpg", "2")]);
    assert!(prepare(&root, steps(&root, &["a.pdf > Documents/a.pdf"]), false).unwrap_err().contains("is not a folder"));
    let tidy = tidy(&root, &["a.pdf > New/a.pdf", "b.jpg > Pictures/b.jpg"]);
    // It came after all was looked at.
    fs::write(root.join("New"), "x").unwrap();
    let problems = done(&tidy, &Past::default(), &FakeBin::new());
    assert_eq!(problems, ["“New” is not a folder."]);
    assert_eq!(listing(&root), ["Documents=a file", "New=x", "Pictures/", "Pictures/b.jpg=2", "a.pdf=1"]);
}

#[test]
fn refuses_what_cannot_be_undone_or_leads_elsewhere() {
    let (_kept, root) = tree(&[("in/a", "1"), ("in/f/b", "2"), ("in/c", "3"), ("out/d", "4")]);
    let folder = root.join("in");
    let before = listing(&root);
    let refused = |words: &[&str]| prepare(&folder, steps(&root, words), false).unwrap_err();
    for words in [
        // Not in the folder, twice, in a folder that goes too, and into itself.
        &["out/d > in/d"][..],
        &["in/a > in/x/a", "in/a > in/y/a"],
        &["in/f > in/x/f", "in/f/b > in/b"],
        &["in/f > in/f/g/f"],
        &["in/f > in/x/f", "in/a > in/f/a"],
        // A place that is not there, and no good names.
        &["in/a > there/a"],
        &["in/a > in/a/b"],
        &[],
    ] {
        assert!(!refused(words).is_empty(), "{words:?}");
    }
    #[cfg(windows)]
    for words in ["in/a > in/con/a", "in/a > in/x /a", "in/a > in/x/a?", "in/a > in/a."] {
        assert!(!refused(&[words]).is_empty(), "{words:?}");
    }
    assert_eq!(listing(&root), before);
}

#[test]
fn leaves_all_where_there_is_no_bin_or_when_it_is_cancelled() {
    let (_kept, root) = tree(&[("a", "1"), ("b", "2")]);
    let before = listing(&root);
    let tidy = tidy(&root, &["a > bin", "b > x/b"]);
    let mut host = FakeHost::new();
    host.most_bytes = 0;
    let (made, step) = tidy.run(&host, &FakeBin::new());
    assert!(made.is_empty() && step.is_empty());
    assert_eq!(listing(&root), before);
    let mut bin = FakeBin::new();
    bin.is_there = false;
    let problems = done(&tidy, &Past::default(), &bin);
    assert!(problems.len() == 1 && problems[0].contains("left as it is"), "{problems:?}");
    assert_eq!(listing(&root), ["a=1", "x/", "x/b=2"]);
}

#[test]
fn cancelled_in_the_middle_it_can_still_be_undone() {
    let (_kept, root) = tree(&[("a", "1234"), ("b", "5678"), ("c", "9012")]);
    let before = listing(&root);
    let mut tidy = tidy(&root, &["a > x/a", "b > x/b", "c > y/c"]);
    // One after another, as to another drive.
    tidy.never_renames = true;
    let mut host = FakeHost::new();
    host.most_bytes = 1;
    let (bin, past) = (FakeBin::new(), Past::default());
    let (_, step) = tidy.run(&host, &bin);
    past.add(tidy.label(), step);
    let left = listing(&root);
    // macOS can copy without telling of bytes.
    if cfg!(windows) {
        assert!(left.contains(&"c=9012".to_string()) && !left.contains(&"y/".to_string()), "{left:?}");
    }
    if past.history().undo.is_some() {
        past.turn(true, &FakeHost::new(), &bin).unwrap();
    }
    assert_eq!(listing(&root), before);
}

#[test]
fn says_what_stays_in_a_bin_that_gives_nothing_back() {
    let (_kept, root) = tree(&[("a", "1"), ("b", "2")]);
    let mut bin = FakeBin::new();
    bin.restores = false;
    let past = Past::default();
    done(&tidy(&root, &["a > bin", "b > x/b"]), &past, &bin);
    let problem = past.turn(true, &FakeHost::new(), &bin).unwrap_err();
    assert!(problem.contains("“a” is in the"), "{problem}");
    assert_eq!(listing(&root), ["b=2"]);
}

#[test]
fn gives_what_to_select_in_the_folder() {
    let (_kept, root) = tree(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let (mut made, _) = tidy(&root, &["a > x/y/a", "b > x/b", "c > d"]).run(&FakeHost::new(), &FakeBin::new());
    made.sort();
    assert_eq!(made, [root.join("d"), root.join("x")]);
}

/// Many at once must not meet in their names: the first hundred all want the same one.
#[test]
fn does_many_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let root = files::exact(&folder.path().canonicalize().unwrap());
    for number in 0..1_000 {
        fs::write(root.join(format!("{number}.txt")), number.to_string()).unwrap();
    }
    let (items, _) = scan::read(&files::shown(&root), true).unwrap();
    let to = |item: &item::Item| if item.size < 3 { "same.txt".to_string() } else { item.name.clone() };
    let asked = items
        .iter()
        .map(|item| Asked {
            path: folder.path().join(&item.name),
            size: item.size,
            modified: item.modified,
            is_folder: false,
            deed: Deed::Move { to: folder.path().join(item.size.to_string()).join(to(item)) },
        })
        .collect();
    let tidy = prepare(folder.path(), asked, false).unwrap();
    let past = Past::default();
    let started = std::time::Instant::now();
    assert_eq!(done(&tidy, &past, &FakeBin::new()), Vec::<String>::new());
    println!("{} ms", started.elapsed().as_millis());
    assert_eq!(listing(&root).iter().filter(|name| !name.ends_with('/')).count(), 1_000);
    past.turn(true, &FakeHost::new(), &FakeBin::new()).unwrap();
    let names = listing(&root);
    assert!(names.len() == 1_000 && names.iter().all(|line| line.split_once(".txt=").is_some_and(|(name, contents)| name == contents)));
}

#[test]
fn understands_what_the_page_sends() {
    let text = r#"[{"path":"C:\\a","size":5,"modified":1700000000123,"isFolder":false,"deed":{"does":"move","to":"C:\\b\\a"}},
        {"path":"C:\\b","size":0,"modified":0,"isFolder":true,"deed":{"does":"trash"}},
        {"path":"C:\\c","size":0,"modified":0,"isFolder":false,"deed":{"does":"tag","tag":"red"}}]"#;
    let asked: Vec<Asked> = serde_json::from_str(text).unwrap();
    assert!(matches!(&asked[0].deed, Deed::Move { to } if to == Path::new("C:\\b\\a")));
    assert!(matches!(asked[1].deed, Deed::Trash));
    assert!(matches!(&asked[2].deed, Deed::Tag { tag } if tag == "red"));
}

/// The command `files_below` asks for this.
#[test]
fn a_search_for_nothing_gives_all_that_is_below() {
    let (_kept, root) = tree(&[("a", "1"), ("b/c", "2"), ("b/d/", "")]);
    let (items, what) = scan::search(&files::shown(&root), &scan::Query::default(), false, 10, &AtomicBool::new(false), &|_, _| {}).unwrap();
    let mut names: Vec<String> = items.into_iter().map(|item| item.name.replace('\\', "/")).collect();
    names.sort();
    assert_eq!((names, what), (["a", "b", "b/c", "b/d"].map(String::from).to_vec(), 0));
}

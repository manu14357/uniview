use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime};

use super::past::{Again, Past, Step};
use super::plan::{prepare, Plan, Request};
use super::testing::{add, listing, tree, FakeBin, FakeHost};
use super::transfer::Conflict;
use super::work::{Choice, Host, JobKind, JobState, Work};
use super::{copy_all, files, Silent};

fn plan_of(kind: JobKind, sources: &[PathBuf], target: &Path, conflict: Conflict, bin: &FakeBin) -> Result<Plan, String> {
    let target = (!target.as_os_str().is_empty()).then(|| target.to_path_buf());
    prepare(&Request { kind, sources: sources.to_vec(), target, conflict, verify: false }, bin)
}

/// Does it, and expects no problems.
fn done(kind: JobKind, sources: &[PathBuf], target: &Path, conflict: Conflict, bin: &FakeBin) -> (Vec<PathBuf>, Step) {
    let host = FakeHost::new();
    let result = plan_of(kind, sources, target, conflict, bin).unwrap().run(&host, bin);
    assert_eq!(host.problems(), Vec::<String>::new());
    result
}

const NOWHERE: &str = "";

#[test]
fn copies_a_tree() {
    let (_kept, root) = tree(&[("from/a", "1"), ("from/sub/b", "2"), ("from/sub/deep/c", "3"), ("from/empty/", ""), ("to/", "")]);
    let large = vec![7u8; 3 << 20];
    fs::write(root.join("from").join("large"), &large).unwrap();
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    let old = fs::File::options().write(true).open(root.join("from").join("a")).unwrap();
    old.set_times(fs::FileTimes::new().set_modified(time)).unwrap();
    drop(old);
    let before = fs::metadata(root.join("from").join("sub")).unwrap().modified().unwrap();
    let (made, _) = done(JobKind::Copy, &[root.join("from")], &root.join("to"), Conflict::Ask, &FakeBin::new());
    let copy = root.join("to").join("from");
    assert_eq!(made, [copy.clone()]);
    assert_eq!(listing(&copy), listing(&root.join("from")));
    assert_eq!(fs::read(copy.join("large")).unwrap(), large);
    assert_eq!(fs::metadata(copy.join("a")).unwrap().modified().unwrap(), time);
    assert_eq!(fs::metadata(copy.join("sub")).unwrap().modified().unwrap(), before);
}

#[test]
fn keeps_to_the_choice_for_the_same_name() {
    let cases: [(Conflict, Choice, &[&str], u64, u64); 6] = [
        (Conflict::Replace, Choice::Cancel, &["a=new", "b=b"], 0, 0),
        (Conflict::Skip, Choice::Cancel, &["a=old", "b=b"], 0, 1),
        (Conflict::Both, Choice::Cancel, &["a (2)=new", "a=old", "b=b"], 0, 0),
        (Conflict::Ask, Choice::Replace, &["a=new", "b=b"], 1, 0),
        (Conflict::Ask, Choice::Skip, &["a=old", "b=b"], 1, 1),
        (Conflict::Ask, Choice::Both, &["a (2)=new", "a=old", "b=b"], 1, 0),
    ];
    for kind in [JobKind::Copy, JobKind::Move] {
        for has_bin in [true, false] {
            for never_renames in [true, false] {
                for (conflict, answer, expected, asked, skipped) in cases {
                    let (_kept, root) = tree(&[("from/a", "new"), ("from/b", "b"), ("to/a", "old")]);
                    let mut bin = FakeBin::new();
                    bin.is_there = has_bin;
                    let mut host = FakeHost::new();
                    host.answer = answer;
                    let sources = [root.join("from").join("a"), root.join("from").join("b")];
                    let mut plan = plan_of(kind, &sources, &root.join("to"), conflict, &bin).unwrap();
                    plan.never_renames = never_renames;
                    plan.run(&host, &bin);
                    let case = format!("{kind:?} {conflict:?} {answer:?} bin: {has_bin} copies: {never_renames}");
                    assert_eq!(listing(&root.join("to")), expected, "{case}");
                    assert_eq!((host.asked.load(Ordering::SeqCst), host.skipped.load(Ordering::SeqCst)), (asked, skipped), "{case}");
                    assert_eq!(host.problems(), Vec::<String>::new(), "{case}");
                    let left: &[&str] = match (kind, skipped) {
                        (JobKind::Copy, _) => &["a=new", "b=b"],
                        (_, 1) => &["a=new"],
                        _ => &[],
                    };
                    assert_eq!(listing(&root.join("from")), left, "{case}");
                }
            }
        }
    }
}

#[test]
fn copies_beside_itself_in_its_own_folder() {
    let (_kept, root) = tree(&[("a.stp", "1"), ("sub/b", "2")]);
    let bin = FakeBin::new();
    done(JobKind::Copy, &[root.join("a.stp"), root.join("sub")], &root, Conflict::Replace, &bin);
    assert_eq!(listing(&root), ["a (2).stp=1", "a.stp=1", "sub (2)/", "sub (2)/b=2", "sub/", "sub/b=2"]);
    let before = listing(&root);
    let (made, step) = done(JobKind::Move, &[root.join("a.stp")], &root, Conflict::Replace, &bin);
    assert_eq!((listing(&root), made, step.is_empty()), (before, vec![root.join("a.stp")], true));
}

#[test]
fn a_file_and_a_folder_stay_beside_each_other() {
    let (_kept, root) = tree(&[("from/x", "file"), ("to/x/y", "1"), ("from/z/w", "2"), ("to/z", "file")]);
    done(JobKind::Copy, &[root.join("from").join("x"), root.join("from").join("z")], &root.join("to"), Conflict::Replace, &FakeBin::new());
    assert_eq!(listing(&root.join("to")), ["x (2)=file", "x/", "x/y=1", "z (2)/", "z (2)/w=2", "z=file"]);
}

#[test]
fn leaves_no_half_files_when_it_is_cancelled() {
    for kind in [JobKind::Copy, JobKind::Move] {
        let (_kept, root) = tree(&[("from/", ""), ("to/", "")]);
        let source = root.join("from").join("large");
        fs::write(&source, vec![1u8; 48 << 20]).unwrap();
        let bin = FakeBin::new();
        let mut host = FakeHost::new();
        host.most_bytes = 1;
        let mut plan = plan_of(kind, &[source.clone()], &root.join("to"), Conflict::Ask, &bin).unwrap();
        plan.never_renames = true;
        let (made, step) = plan.run(&host, &bin);
        // macOS can copy a file of any size at once.
        if !cfg!(target_os = "macos") {
            assert!(made.is_empty() && step.is_empty());
            assert_eq!(listing(&root.join("to")), Vec::<String>::new(), "{kind:?}");
            assert_eq!(fs::metadata(&source).unwrap().len(), 48 << 20);
        }
    }
}

#[test]
fn moves_and_merges_folders() {
    for never_renames in [false, true] {
        let (_kept, root) = tree(&[("from/s/a", "new"), ("from/s/deep/b", "2"), ("from/t/c", "3"), ("to/s/a", "old"), ("to/s/deep/d", "4")]);
        let bin = FakeBin::new();
        let host = FakeHost::new();
        let sources = [root.join("from").join("s"), root.join("from").join("t")];
        let mut plan = plan_of(JobKind::Move, &sources, &root.join("to"), Conflict::Skip, &bin).unwrap();
        plan.never_renames = never_renames;
        plan.run(&host, &bin);
        assert_eq!(host.problems(), Vec::<String>::new());
        assert_eq!(listing(&root.join("to")), ["s/", "s/a=old", "s/deep/", "s/deep/b=2", "s/deep/d=4", "t/", "t/c=3"]);
        // What was skipped is still there, and only that.
        assert_eq!(listing(&root.join("from")), ["s/", "s/a=new"]);
    }
}

#[test]
fn files_of_one_job_do_not_replace_each_other() {
    for has_bin in [true, false] {
        let (_kept, root) = tree(&[("p/a", "1"), ("q/a", "2"), ("r/a", "3"), ("to/a", "old")]);
        let mut bin = FakeBin::new();
        bin.is_there = has_bin;
        let sources = ["p", "q", "r"].map(|folder| root.join(folder).join("a"));
        done(JobKind::Move, &sources, &root.join("to"), Conflict::Replace, &bin);
        let mut contents: Vec<String> = listing(&root.join("to")).iter().map(|line| line.split('=').nth(1).unwrap().to_string()).collect();
        contents.sort();
        assert_eq!(contents, ["1", "2", "3"]);
    }
}

#[test]
fn a_chosen_file_that_is_there_already_is_not_replaced() {
    let (_kept, root) = tree(&[("from/a", "1"), ("to/a", "2")]);
    let sources = ["from", "to"].map(|folder| root.join(folder).join("a"));
    done(JobKind::Move, &sources, &root.join("to"), Conflict::Replace, &FakeBin::new());
    assert_eq!(listing(&root), ["from/", "to/", "to/a (2)=1", "to/a=2"]);
}

#[test]
fn refuses_what_cannot_be() {
    let (_kept, root) = tree(&[("f/sub/x", "1"), ("a", "2")]);
    let bin = FakeBin::new();
    for kind in [JobKind::Copy, JobKind::Move] {
        for target in [root.join("f"), root.join("f").join("sub")] {
            assert!(plan_of(kind, &[root.join("f")], &target, Conflict::Ask, &bin).unwrap_err().contains("into itself"));
        }
        assert!(plan_of(kind, &[root.join("a")], &root.join("gone"), Conflict::Ask, &bin).is_err());
        assert!(plan_of(kind, &[root.join("a")], &root.join("a"), Conflict::Ask, &bin).is_err());
        assert!(plan_of(kind, &[], &root, Conflict::Ask, &bin).is_err());
        assert!(plan_of(kind, &["a".into()], &root, Conflict::Ask, &bin).is_err());
    }
    let home = std::env::home_dir().unwrap();
    for kind in [JobKind::Trash, JobKind::Delete, JobKind::Move] {
        for path in [home.as_path(), home.ancestors().last().unwrap()] {
            assert!(plan_of(kind, &[path.to_path_buf()], &root, Conflict::Ask, &bin).is_err(), "{kind:?} {path:?}");
        }
    }
    let mut none = FakeBin::new();
    none.is_there = false;
    assert!(plan_of(JobKind::Trash, &[root.join("a")], Path::new(NOWHERE), Conflict::Ask, &none).unwrap_err().contains("without a"));
    assert!(root.join("a").exists());
}

#[test]
fn reads_copies_again() {
    let (_kept, root) = tree(&[("from/a", "1"), ("from/b", ""), ("to/", "")]);
    fs::write(root.join("from").join("c"), vec![3u8; (2 << 20) + 5]).unwrap();
    let bin = FakeBin::new();
    let host = FakeHost::new();
    let mut plan = plan_of(JobKind::Move, &[root.join("from")], &root.join("to"), Conflict::Ask, &bin).unwrap();
    (plan.verifies, plan.never_renames) = (true, true);
    let before = listing(&root.join("from"));
    plan.run(&host, &bin);
    assert_eq!(host.problems(), Vec::<String>::new());
    assert_eq!(listing(&root.join("to").join("from")), before);
    assert!(!root.join("from").exists());
}

/// A link to a folder, if this system allows one without special rights.
#[cfg(windows)]
fn link(to: &Path, at: &Path) -> bool {
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(files::shown(at)).arg(files::shown(to)).output();
    made.is_ok_and(|made| made.status.success())
}

#[cfg(not(windows))]
fn link(to: &Path, at: &Path) -> bool {
    std::os::unix::fs::symlink(to, at).is_ok()
}

#[test]
fn never_deletes_what_a_link_leads_to() {
    let (_kept, root) = tree(&[("kept/a", "1"), ("gone/b", "2")]);
    assert!(link(&root.join("kept"), &root.join("gone").join("link")));
    assert!(link(&root.join("kept"), &root.join("alone")));
    done(JobKind::Delete, &[root.join("gone"), root.join("alone")], Path::new(NOWHERE), Conflict::Ask, &FakeBin::new());
    assert_eq!(listing(&root), ["kept/", "kept/a=1"]);
}

#[test]
fn does_not_follow_links_in_a_circle() {
    let (_kept, root) = tree(&[("from/a", "1"), ("to/", "")]);
    assert!(link(&root.join("from"), &root.join("from").join("again")));
    let bin = FakeBin::new();
    let host = FakeHost::new();
    plan_of(JobKind::Copy, &[root.join("from")], &root.join("to"), Conflict::Ask, &bin).unwrap().run(&host, &bin);
    let found = listing(&root.join("to"));
    // Windows lets not everybody make links: then it is said.
    if host.problems().is_empty() {
        assert_eq!(found, ["from/", "from/a=1", "from/again->"]);
    } else {
        assert_eq!((found, host.problems().len()), (vec!["from/".to_string(), "from/a=1".into()], 1));
    }
}

#[test]
fn deletes_files_that_are_read_only() {
    let (_kept, root) = tree(&[("f/a", "1"), ("f/sub/b", "2"), ("stays", "3")]);
    let path = root.join("f").join("a");
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    done(JobKind::Delete, &[root.join("f"), root.join("f").join("sub")], Path::new(NOWHERE), Conflict::Ask, &FakeBin::new());
    assert_eq!(listing(&root), ["stays=3"]);
}

/// Undoes and redoes a step, and looks that each gives what was there before.
fn goes_both_ways(root: &Path, before: &[String], step: Step, bin: &FakeBin) {
    let after = listing(root);
    let past = Past::default();
    past.add("Test".into(), step);
    for _ in 0..2 {
        past.turn(true, &FakeHost::new(), bin).unwrap();
        assert_eq!(listing(root), before);
        assert_eq!((past.history().undo, past.history().redo), (None, Some("Test".into())));
        past.turn(false, &FakeHost::new(), bin).unwrap();
        assert_eq!(listing(root), after);
        assert_eq!((past.history().undo, past.history().redo), (Some("Test".into()), None));
    }
}

#[test]
fn undoes_a_copy_and_what_it_replaced() {
    let (_kept, root) = tree(&[("from/s/a", "new"), ("from/s/n/b", "2"), ("to/s/a", "old"), ("to/s/c", "3")]);
    let (bin, before) = (FakeBin::new(), listing(&root));
    let (_, step) = done(JobKind::Copy, &[root.join("from").join("s")], &root.join("to"), Conflict::Replace, &bin);
    assert_eq!(listing(&root.join("to")), ["s/", "s/a=new", "s/c=3", "s/n/", "s/n/b=2"]);
    goes_both_ways(&root, &before, step, &bin);
}

#[test]
fn undoes_a_move_and_what_it_replaced() {
    for never_renames in [false, true] {
        let (_kept, root) = tree(&[("from/s/a", "new"), ("from/s/n/b", "2"), ("from/x", "4"), ("to/s/a", "old"), ("to/s/c", "3")]);
        let (bin, before, host) = (FakeBin::new(), listing(&root), FakeHost::new());
        let sources = [root.join("from").join("s"), root.join("from").join("x")];
        let mut plan = plan_of(JobKind::Move, &sources, &root.join("to"), Conflict::Replace, &bin).unwrap();
        plan.never_renames = never_renames;
        let (_, step) = plan.run(&host, &bin);
        assert_eq!(listing(&root), ["from/", "to/", "to/s/", "to/s/a=new", "to/s/c=3", "to/s/n/", "to/s/n/b=2", "to/x=4"]);
        goes_both_ways(&root, &before, step, &bin);
    }
}

#[test]
fn undoes_deleting_and_new_names() {
    let (_kept, root) = tree(&[("a", "1"), ("b", "2"), ("s/c", "3")]);
    let (bin, before) = (FakeBin::new(), listing(&root));
    let (_, step) = done(JobKind::Trash, &[root.join("a"), root.join("s")], Path::new(NOWHERE), Conflict::Ask, &bin);
    assert_eq!(listing(&root), ["b=2"]);
    goes_both_ways(&root, &before, step, &bin);

    let (_kept, root) = tree(&[("a", "1"), ("b", "2")]);
    let before = listing(&root);
    let pairs = vec![(root.join("a"), root.join("b")), (root.join("b"), root.join("a"))];
    super::rename::rename_all(&pairs, &|_| {}).unwrap();
    goes_both_ways(&root, &before, Step::of_rename(pairs), &bin);
}

#[test]
fn makes_new_things_again_where_the_bin_gives_nothing_back() {
    let (_kept, root) = tree(&[("from/a", "1"), ("to/", "")]);
    let mut bin = FakeBin::new();
    bin.restores = false;
    let before = listing(&root);
    let (_, step) = done(JobKind::Copy, &[root.join("from").join("a")], &root.join("to"), Conflict::Ask, &bin);
    goes_both_ways(&root, &before, step, &bin);
    let before = listing(&root);
    let step = Step::making(Again::Folder(root.join("new")), &FakeHost::new(), &bin).unwrap();
    goes_both_ways(&root, &before, step, &bin);
    assert!(Step::making(Again::File(root.join("new")), &FakeHost::new(), &bin).is_err());
    let (_, step) = done(JobKind::Trash, &[root.join("new")], Path::new(NOWHERE), Conflict::Ask, &bin);
    assert!(step.is_empty());
}

#[test]
fn makes_a_pasted_file_and_takes_it_back() {
    for restores in [true, false] {
        let (_kept, root) = tree(&[("a", "1")]);
        let mut bin = FakeBin::new();
        bin.restores = restores;
        let before = listing(&root);
        let filled = |name: &str, contents: &[u8]| Again::Filled(root.join(name), Arc::new(contents.to_vec()));
        let step = Step::making(filled("new.txt", b"text"), &FakeHost::new(), &bin).unwrap();
        assert_eq!(listing(&root), ["a=1", "new.txt=text"]);
        assert_eq!(step.again.is_some(), !restores);
        goes_both_ways(&root, &before, step, &bin);
        // What is there stays as it is.
        assert!(Step::making(filled("a", b"other"), &FakeHost::new(), &bin).is_err());
        assert!(listing(&root).contains(&"a=1".to_string()));
    }
}

#[test]
fn offers_no_way_back_that_would_delete_for_good() {
    let (_kept, root) = tree(&[("from/a", "new"), ("from/b", "2"), ("to/a", "old")]);
    let mut bin = FakeBin::new();
    bin.is_there = false;
    let (_, step) = done(JobKind::Copy, &[root.join("from").join("b")], &root.join("to"), Conflict::Ask, &bin);
    assert!(step.is_empty());
    // A move can go back, but what it replaced is gone, which is said.
    let (_, step) = done(JobKind::Move, &[root.join("from").join("a")], &root.join("to"), Conflict::Replace, &bin);
    let past = Past::default();
    past.add("Move “a”".into(), step);
    let problem = past.turn(true, &FakeHost::new(), &bin).unwrap_err();
    assert!(problem.contains("cannot come back"), "{problem}");
    assert_eq!(listing(&root), ["from/", "from/a=new", "from/b=2", "to/", "to/b=2"]);
    assert_eq!(past.history().redo.as_deref(), Some("Move “a”"));
}

#[test]
fn does_not_undo_over_something_new() {
    let (_kept, root) = tree(&[("from/a", "1"), ("to/", "")]);
    let bin = FakeBin::new();
    let (_, step) = done(JobKind::Move, &[root.join("from").join("a")], &root.join("to"), Conflict::Ask, &bin);
    let past = Past::default();
    past.add("Move".into(), step);
    add(&root, &[("from/a", "another")]);
    let before = listing(&root);
    assert!(past.turn(true, &FakeHost::new(), &bin).unwrap_err().contains("something else"));
    assert_eq!(listing(&root), before);
    // It can be tried again after that is out of the way.
    fs::remove_file(root.join("from").join("a")).unwrap();
    past.turn(true, &FakeHost::new(), &bin).unwrap();
    assert_eq!(listing(&root), ["from/", "from/a=1", "to/"]);
    // And when the file itself is gone, the step is gone too.
    fs::remove_file(root.join("from").join("a")).unwrap();
    assert!(past.turn(false, &FakeHost::new(), &bin).is_err());
    assert_eq!((past.history().undo, past.history().redo), (None, None));
    assert!(past.turn(true, &FakeHost::new(), &bin).is_err());
}

#[test]
fn makes_the_old_folder_again_to_move_back() {
    let (_kept, root) = tree(&[("from/deep/a", "1"), ("to/", "")]);
    let (bin, before) = (FakeBin::new(), listing(&root));
    let (_, step) = done(JobKind::Move, &[root.join("from").join("deep").join("a")], &root.join("to"), Conflict::Ask, &bin);
    fs::remove_dir_all(root.join("from")).unwrap();
    let past = Past::default();
    past.add("Move".into(), step);
    past.turn(true, &FakeHost::new(), &bin).unwrap();
    assert_eq!(listing(&root), before);
}

#[test]
fn keeps_a_hundred_steps() {
    let past = Past::default();
    for number in 0..150 {
        past.add(number.to_string(), Step::of_rename(vec![("a".into(), "b".into())]));
    }
    assert_eq!(past.history().undo.as_deref(), Some("149"));
    let mut count = 0;
    // None of these files are there, so each step goes.
    while past.history().undo.is_some() {
        assert!(past.turn(true, &FakeHost::new(), &FakeBin::new()).is_err());
        count += 1;
    }
    assert_eq!(count, 100);
}

#[test]
fn packs_and_extracts() {
    let (_kept, root) = tree(&[("from/a", "1"), ("from/sub/b", "2"), ("to/a", "old"), ("to/sub/c", "3")]);
    let bin = FakeBin::new();
    let archive = root.join("from.zip");
    let (made, _) = done(JobKind::Pack, &[root.join("from")], &archive, Conflict::Ask, &bin);
    assert_eq!(made, [archive.clone()]);
    let (made, _) = done(JobKind::Pack, &[root.join("from")], &archive, Conflict::Ask, &bin);
    assert_eq!(made, [root.join("from (2).zip")]);
    let (made, _) = done(JobKind::Extract, &[archive.clone()], &root.join("to"), Conflict::Ask, &bin);
    assert_eq!(made, [root.join("to").join("from")]);
    assert_eq!(listing(&made[0]), ["from/", "from/a=1", "from/sub/", "from/sub/b=2"]);
    // A copy of something inside goes by the rules for the same name.
    let inside = ["a", "sub"].map(|name| archive.join("from").join(name));
    let before = listing(&root);
    let (_, step) = done(JobKind::Copy, &inside, &root.join("to"), Conflict::Replace, &bin);
    let found = listing(&root.join("to"));
    assert!(found.contains(&"a=1".to_string()) && found.contains(&"sub/b=2".to_string()), "{found:?}");
    assert!(!found.iter().any(|line| line.contains(files::PART)), "{found:?}");
    goes_both_ways(&root, &before, step, &bin);
    for kind in [JobKind::Move, JobKind::Trash, JobKind::Delete] {
        assert!(plan_of(kind, &inside, &root.join("to"), Conflict::Ask, &bin).is_err());
    }
    assert!(plan_of(JobKind::Copy, &[root.join("from")], &archive, Conflict::Ask, &bin).is_err());
    assert!(plan_of(JobKind::Extract, &[root.join("from").join("a")], &root, Conflict::Ask, &bin).is_err());
}

#[test]
fn asks_the_page_and_waits() {
    let (_kept, root) = tree(&[("from/a", "new"), ("from/b", "new"), ("to/a", "old"), ("to/b", "old")]);
    let bin = FakeBin::new();
    let sources = [root.join("from").join("a"), root.join("from").join("b")];
    let plan = plan_of(JobKind::Copy, &sources, &root.join("to"), Conflict::Ask, &bin).unwrap();
    let (send, told) = mpsc::channel();
    let work = Arc::new(Work::new(1, JobKind::Copy, &root.join("to"), move |job| drop(send.send(job.clone())), |_| {}));
    let own = work.clone();
    let job = std::thread::spawn(move || {
        let (made, _) = plan.run(&*own, &bin);
        own.finish(&made);
        assert!(!own.is_ended());
    });
    let mut asked = 0;
    let last = loop {
        let job = told.recv_timeout(Duration::from_secs(20)).unwrap();
        match job.state {
            JobState::Asking if asked == 0 => {
                asked += 1;
                let question = job.question.unwrap();
                assert!(question.from.path.contains("from") && question.to.path.contains("to"));
                assert_eq!((question.from.size, question.to.size), (3, 3));
                work.answer(Choice::Both, true);
            }
            JobState::Done => break job,
            _ => {}
        }
    };
    job.join().unwrap();
    assert_eq!((last.files, last.all_files, last.bytes, last.all_bytes, last.problems.len()), (2, 2, 6, 6, 0));
    assert_eq!(listing(&root.join("to")), ["a (2)=new", "a=old", "b (2)=new", "b=old"]);
}

#[test]
fn copies_without_questions_for_the_speed_test() {
    let (_kept, root) = tree(&[("from/a", "1"), ("from/sub/b", "2"), ("to/", "")]);
    copy_all(&[files::shown(&root.join("from"))], &files::shown(&root.join("to")), &Silent).unwrap();
    assert_eq!(listing(&root.join("to").join("from")), listing(&root.join("from")));
    assert!(copy_all(&[root.join("gone")], &root.join("to"), &Silent).is_err());
}

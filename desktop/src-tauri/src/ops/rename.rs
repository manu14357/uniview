//! Gives files other names: all of them, or none.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::files;

/// Renames from the first path of each pair to the second, also when they swap their names.
/// If one cannot be renamed, the others get their old names back. `lets_go` is called before each one.
pub fn rename_all(pairs: &[(PathBuf, PathBuf)], lets_go: &dyn Fn(&Path)) -> Result<(), String> {
    let pairs: Vec<&(PathBuf, PathBuf)> = pairs.iter().filter(|(from, to)| from != to).collect();
    let sources: HashSet<String> = pairs.iter().map(|(from, _)| files::key(from)).collect();
    if sources.len() < pairs.len() {
        return Err("A file cannot get two names. Nothing was renamed.".into());
    }
    let mut targets = HashSet::new();
    for (from, to) in &pairs {
        let name = files::name_of(to);
        std::fs::symlink_metadata(from).map_err(|error| files::in_words(&error, from))?;
        if !targets.insert(files::key(to)) {
            return Err(format!("Two files would be named “{name}”. Nothing was renamed."));
        }
        if !sources.contains(&files::key(to)) && files::is_there(to) {
            return Err(format!("There is already something named “{name}”. Nothing was renamed."));
        }
        // The path of the one inside would change with the folder.
        if from.ancestors().skip(1).any(|above| sources.contains(&files::key(above))) {
            return Err(format!("“{}” is in a folder that gets another name too. Rename one after the other.", files::name_of(from)));
        }
    }
    // Those go aside first whose new name another one still has. Then all the others can have theirs.
    let (mut aside, mut direct, mut last) = (Vec::new(), Vec::new(), Vec::new());
    for (from, to) in pairs {
        if files::key(from) != files::key(to) && sources.contains(&files::key(to)) {
            let between = files::part_path(files::folder_of(from), &files::name_of(from));
            aside.push((from.clone(), between.clone()));
            last.push((between, to.clone()));
        } else {
            direct.push((from.clone(), to.clone()));
        }
    }
    let steps: Vec<(PathBuf, PathBuf)> = aside.into_iter().chain(direct).chain(last).collect();
    for (at, (from, to)) in steps.iter().enumerate() {
        lets_go(from);
        let Err(error) = files::rename_any(from, to) else { continue };
        // What it is called in the window, also if it has a name of ours for now.
        let shown = steps.iter().find(|(_, between)| between == from).map_or(from, |(first, _)| first);
        let is_taken = error.kind() == std::io::ErrorKind::AlreadyExists;
        let reason = files::in_words(&error, if is_taken { to } else { shown });
        let mut lost = Vec::new();
        for (from, to) in steps[..at].iter().rev() {
            lets_go(to);
            if files::rename_any(to, from).is_err() {
                lost.push(format!("“{}” is now named “{}”.", files::name_of(from), files::name_of(to)));
            }
        }
        return Err(if lost.is_empty() { format!("{reason} Nothing was renamed.") } else { format!("{reason} {}", lost.join(" ")) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testing::{listing, tree};
    use super::*;

    fn rename(root: &Path, names: &[(&str, &str)]) -> Result<(), String> {
        let pairs: Vec<_> = names.iter().map(|(from, to)| (root.join(from), root.join(to))).collect();
        rename_all(&pairs, &|_| {})
    }

    #[test]
    fn swaps_and_shifts_names() {
        let (_kept, root) = tree(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]);
        rename(&root, &[("a", "b"), ("b", "a")]).unwrap();
        assert_eq!(listing(&root), ["a=2", "b=1", "c=3", "d=4"]);
        rename(&root, &[("b", "c"), ("c", "d"), ("d", "e")]).unwrap();
        assert_eq!(listing(&root), ["a=2", "c=1", "d=3", "e=4"]);
    }

    #[test]
    fn changes_only_large_letters() {
        let (_kept, root) = tree(&[("part.stp", "1"), ("sub/x", "2")]);
        rename(&root, &[("part.stp", "PART.stp"), ("sub", "Sub")]).unwrap();
        assert_eq!(listing(&root), ["PART.stp=1", "Sub/", "Sub/x=2"]);
    }

    #[test]
    fn never_takes_a_name_that_is_there() {
        let (_kept, root) = tree(&[("a", "1"), ("b", "2"), ("c", "3")]);
        for names in [&[("a", "b")][..], &[("a", "x"), ("b", "c")], &[("a", "x"), ("b", "x")], &[("a", "x"), ("gone", "y")]] {
            assert!(rename(&root, names).is_err(), "{names:?}");
            assert_eq!(listing(&root), ["a=1", "b=2", "c=3"], "{names:?}");
        }
    }

    #[test]
    fn goes_back_when_one_fails() {
        let (_kept, root) = tree(&[("a", "1"), ("b", "2"), ("c", "3")]);
        // The last one fails only when it is its turn: its folder is not there.
        let problem = rename(&root, &[("a", "b"), ("b", "a"), ("c", "not there/c")]).unwrap_err();
        assert!(problem.contains("Nothing was renamed"), "{problem}");
        assert_eq!(listing(&root), ["a=1", "b=2", "c=3"]);
    }

    #[test]
    fn refuses_a_folder_together_with_what_is_in_it() {
        let (_kept, root) = tree(&[("f/a", "1")]);
        assert!(rename(&root, &[("f", "g"), ("f/a", "f/b")]).is_err());
        assert_eq!(listing(&root), ["f/", "f/a=1"]);
    }
}

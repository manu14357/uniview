//! The way of files into other programs: they are dragged there, and an assembly can be packed together with its parts.

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Where packed assemblies are until the app is started the next time.
fn place() -> PathBuf {
    std::env::temp_dir().join("UniView-send")
}

/// Removes what was packed before.
pub fn tidy() {
    let _ = fs::remove_dir_all(place());
}

/// The folder that all of these files are in, if they are on the same drive.
fn common_folder(files: &[PathBuf]) -> Option<PathBuf> {
    let mut parents = files.iter().map(|file| file.parent().unwrap_or(file));
    let mut common: Vec<Component> = parents.next()?.components().collect();
    for parent in parents {
        // Windows does not tell large letters from small ones.
        let same = common.iter().zip(parent.components()).take_while(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str())).count();
        common.truncate(same);
    }
    let has_folder = common.iter().any(|part| matches!(part, Component::Normal(_)));
    has_folder.then(|| common.iter().collect())
}

/// The name of each file in the archive. The folders stay as they are, so that the assembly finds its parts again;
/// parts from elsewhere are in a folder of their own.
fn names(assembly: &Path, parts: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut files: Vec<PathBuf> = vec![assembly.to_owned()];
    for part in parts {
        if !files.iter().any(|known| known.as_os_str().eq_ignore_ascii_case(part.as_os_str())) {
            files.push(part.clone());
        }
    }
    let common = common_folder(&files);
    let mut used: Vec<String> = Vec::with_capacity(files.len());
    let mut named = Vec::with_capacity(files.len());
    for (i, file) in files.into_iter().enumerate() {
        let depth = common.as_ref().map(|folder| folder.components().count());
        let inside = match depth {
            Some(depth) => file.components().skip(depth).map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
            None => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                if i == 0 { name.into_owned() } else { format!("Parts/{name}") }
            }
        };
        let mut name = inside.clone();
        let mut again = 1;
        while used.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
            again += 1;
            let (folder, file) = inside.rsplit_once('/').map_or(("", inside.as_str()), |(folder, file)| (folder, file));
            name = if folder.is_empty() { format!("{again}/{file}") } else { format!("{folder}/{again}/{file}") };
        }
        used.push(name.clone());
        named.push((file, name));
    }
    named
}

/// Packs an assembly and its parts into a file beside no other, and tells how much of it is done, from 0 to 1.
pub fn pack(assembly: &Path, parts: &[PathBuf], tell: impl FnMut(f64)) -> io::Result<PathBuf> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let folder = place().join(format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    pack_into(&folder, assembly, parts, tell)
}

fn pack_into(folder: &Path, assembly: &Path, parts: &[PathBuf], mut tell: impl FnMut(f64)) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let target = folder.join(format!("{}.zip", assembly.file_stem().unwrap_or_default().to_string_lossy()));
    let files = names(assembly, parts);
    let all = files.iter().map(|(file, _)| fs::metadata(file).map_or(0, |about| about.len())).sum::<u64>().max(1);
    let mut archive = ZipWriter::new(BufWriter::with_capacity(1 << 20, File::create(&target)?));
    let mut done = 0;
    let mut buffer = vec![0; 1 << 20];
    let result = (|| {
        for (file, name) in &files {
            let mut source = File::open(file)?;
            let size = source.metadata()?.len();
            // Quick rather than small: STEP files still become a fifth of their size.
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1)).large_file(size >= u64::from(u32::MAX));
            archive.start_file(name.as_str(), options).map_err(io::Error::other)?;
            loop {
                let count = source.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                archive.write_all(&buffer[..count])?;
                done += count as u64;
                tell((done as f64 / all as f64).min(1.0));
            }
        }
        archive.finish().map_err(io::Error::other)?.flush()
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(folder);
        return Err(error);
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_an_assembly_with_its_folders() {
        let folder = tempfile::tempdir().unwrap();
        let job = folder.path().join("Job");
        let write = |path: &str, text: &str| {
            let path = job.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        };
        let assembly = write("CAD/pump.iam", "assembly");
        let parts = [write("CAD/Parts/bolt.ipt", "bolt"), write("Library/bolt.ipt", "another bolt"), write("CAD/Parts/bolt.ipt", "bolt")];
        let mut last = 0.0;
        let target = pack_into(&folder.path().join("out"), &assembly, &parts, |share| last = share).unwrap();
        assert_eq!((target.file_name().unwrap().to_str(), last), (Some("pump.zip"), 1.0));
        let mut archive = zip::ZipArchive::new(File::open(target).unwrap()).unwrap();
        let mut found: Vec<(String, String)> = (0..archive.len())
            .map(|i| {
                let mut file = archive.by_index(i).unwrap();
                let mut text = String::new();
                file.read_to_string(&mut text).unwrap();
                (file.name().to_owned(), text)
            })
            .collect();
        found.sort();
        let wanted = [("CAD/Parts/bolt.ipt", "bolt"), ("CAD/pump.iam", "assembly"), ("Library/bolt.ipt", "another bolt")];
        assert_eq!(found, wanted.map(|(name, text)| (name.to_owned(), text.to_owned())));
    }

    #[test]
    fn a_part_that_is_gone_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let assembly = folder.path().join("a.sldasm");
        fs::write(&assembly, "a").unwrap();
        let out = folder.path().join("out");
        assert!(pack_into(&out, &assembly, &[folder.path().join("gone.sldprt")], |_| ()).is_err());
        assert!(!out.exists());
    }

    #[cfg(windows)]
    #[test]
    fn parts_on_another_drive_have_a_folder() {
        let names = names(Path::new(r"C:\job\a.iam"), &[r"W:\lib\nut.ipt".into(), r"W:\old\NUT.ipt".into()]);
        let names: Vec<&str> = names.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["a.iam", "Parts/nut.ipt", "Parts/2/NUT.ipt"]);
    }
}

//! Project files of Inventor (`.ipj`). An assembly names its parts relative to
//! the project, and the project says where its workspace, its libraries and
//! the standard parts of the Content Center are: mostly relative to itself.

use std::path::{Component, Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::parts::pieces;

/// No project file is larger.
const LARGEST: u64 = 4 << 20;

/// The folders that a project looks for parts in.
pub fn folders(project: &Path) -> Vec<PathBuf> {
    let is_small = std::fs::metadata(project).is_ok_and(|about| about.len() <= LARGEST);
    let Some(data) = is_small.then(|| std::fs::read(project).ok()).flatten() else { return Vec::new() };
    let text = match &data[..] {
        [0xff, 0xfe, wide @ ..] => String::from_utf16_lossy(&wide.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        data => String::from_utf8_lossy(data).into_owned(),
    };
    let Some(folder) = project.parent() else { return Vec::new() };
    paths(&text).iter().map(|path| seen_from(folder, path)).collect()
}

/// `<ProjectPath pathtype="Library"><Path>.\Libraries</Path></ProjectPath>` and `<ContentCenterFolder><Path>…`.
fn paths(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<Vec<u8>> = Vec::new();
    let mut found = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => open.push(element.local_name().as_ref().to_vec()),
            Ok(Event::End(_)) => {
                open.pop();
            }
            Ok(Event::Text(text)) => {
                if let [.., above, own] = &open[..] {
                    if own == b"Path" && (above == b"ProjectPath" || above == b"ContentCenterFolder") {
                        found.push(text.decode().unwrap_or_default().trim().to_string());
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => return found.into_iter().filter(|path| !path.is_empty()).collect(),
            _ => {}
        }
    }
}

/// `.\Libraries\Content Center Files\` as seen from the folder of the project. A whole path stays as it is.
fn seen_from(folder: &Path, path: &str) -> PathBuf {
    if Path::new(path).is_absolute() {
        return path.into();
    }
    let mut out = folder.to_path_buf();
    for piece in pieces(path) {
        match Path::new(piece).components().next() {
            Some(Component::ParentDir) => {
                out.pop();
            }
            Some(Component::Normal(name)) => out.push(name),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r#"<?xml version="1.0"?><InventorProject><ProjectOptions><TemplatesFolder><Path>.\Templates\</Path></TemplatesFolder><ContentCenterFolder><PathName/><Path>.\Libraries\Content Center Files\</Path></ContentCenterFolder></ProjectOptions><ProjectPaths pathtype="Workspace"><ProjectPath pathtype="Workspace"><PathName>Workspace</PathName><Path>..\Work</Path></ProjectPath></ProjectPaths></InventorProject>"#;

    #[test]
    fn reads_the_folders_of_a_project() {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("CAD").join("job.ipj");
        std::fs::create_dir(folder.path().join("CAD")).unwrap();
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(PROJECT.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let wanted = [folder.path().join("CAD").join("Libraries").join("Content Center Files"), folder.path().join("Work")];
        for data in [PROJECT.as_bytes(), &wide] {
            std::fs::write(&project, data).unwrap();
            assert_eq!(folders(&project), wanted);
        }
        std::fs::write(&project, "no xml").unwrap();
        assert!(folders(&project).is_empty() && folders(&folder.path().join("gone.ipj")).is_empty());
    }
}

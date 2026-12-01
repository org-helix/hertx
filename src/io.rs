//! `.hertx` project files: JSON, with sample paths stored relative to the project when
//! they sit in its folder (so a project folder can be moved or shared as a whole).

use crate::model::{Project, SampleSource};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "hertx";
const FORMAT: &str = "hertx";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    project: Project,
}

pub fn save(project: &Project, path: &Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut project = project.clone();
    map_paths(&mut project, |p| match p.strip_prefix(dir) {
        Ok(rel) if !dir.as_os_str().is_empty() => rel.to_path_buf(),
        _ => p.to_path_buf(),
    });
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        project,
    };
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    // Write next to the target, then rename: a crash never leaves half a project.
    let tmp = path.with_extension("hertx.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        std::fs::remove_file(&tmp).ok();
        e.to_string()
    })
}

pub fn load(path: &Path) -> Result<Project, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if file.format != FORMAT {
        return Err(format!("not a {FORMAT} file"));
    }
    if file.version > VERSION {
        return Err(format!(
            "made by a newer hertx (format {}, this one reads {VERSION})",
            file.version
        ));
    }
    let dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut project = file.project;
    map_paths(&mut project, |p| {
        if p.is_relative() {
            dir.join(p)
        } else {
            p.to_path_buf()
        }
    });
    project.sanitize();
    Ok(project)
}

fn map_paths(project: &mut Project, f: impl Fn(&Path) -> PathBuf) {
    for ch in &mut project.channels {
        if let Some(SampleSource::File(p)) = &mut ch.source {
            *p = f(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PlayMode;

    #[test]
    fn round_trips_with_relative_sample_paths() {
        let dir = std::env::temp_dir().join(format!("hertx-io-{}", std::process::id()));
        let sub = dir.join("samples");
        std::fs::create_dir_all(&sub).unwrap();
        let mut p = Project::starter();
        p.bpm = 92.5;
        p.view.mode = PlayMode::Song;
        let inside = sub.join("kick.wav");
        let outside = std::env::temp_dir().join("elsewhere").join("snare.wav");
        p.add_channel(&SampleSource::File(inside.clone()));
        p.add_channel(&SampleSource::File(outside.clone()));

        let path = dir.join("beat.hertx");
        save(&p, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"format\": \"hertx\""));
        assert!(!text.contains(&*sub.to_string_lossy().replace('\\', "\\\\")));

        let back = load(&path).unwrap();
        assert_eq!(back, p);
        assert_eq!(
            back.channels[back.channels.len() - 2].source,
            Some(SampleSource::File(inside))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn refuses_other_files() {
        let dir = std::env::temp_dir().join(format!("hertx-io-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.hertx");
        std::fs::write(&path, r#"{"format":"other","version":1,"project":{}}"#).unwrap();
        assert!(load(&path).is_err());
        std::fs::write(&path, r#"{"format":"hertx","version":99,"project":{}}"#).unwrap();
        assert!(load(&path).is_err());
        std::fs::write(
            &path,
            r#"{"format":"hertx","version":1,"project":{"bpm":1000}}"#,
        )
        .unwrap();
        let p = load(&path).unwrap();
        assert_eq!(p.bpm, 300.0);
        assert_eq!(p.patterns.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}

use std::path::{Path, PathBuf};

use crate::library::{Library, LibraryError};
use crate::model::Project;

#[derive(Debug, Clone)]
pub struct Loaded {
    pub project: Project,
    pub library: Library,
    pub project_path: PathBuf,
    pub library_path: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("project file not found: {0}")]
    NotFound(PathBuf),
    #[error("cannot read project {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot parse project {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_yaml::Error,
    },
    #[error(transparent)]
    Library(#[from] LibraryError),
}

/// Load a project. A directory means `harness.yaml` inside it.
/// Library precedence: explicit override, project `library:`, `library.yaml`
/// beside the project, then the library compiled into the binary.
pub fn load(path: &Path, library_override: Option<&Path>) -> Result<Loaded, LoadError> {
    let project_path = if path.is_dir() {
        path.join("harness.yaml")
    } else {
        path.to_path_buf()
    };
    if !project_path.exists() {
        return Err(LoadError::NotFound(project_path));
    }
    let text = std::fs::read_to_string(&project_path).map_err(|source| LoadError::Read {
        path: project_path.clone(),
        source,
    })?;
    let project: Project = serde_yaml::from_str(&text).map_err(|source| LoadError::Parse {
        path: project_path.clone(),
        source,
    })?;
    let base = project_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let (library, library_path) = if let Some(override_path) = library_override {
        let path = if override_path.is_absolute() {
            override_path.to_path_buf()
        } else {
            base.join(override_path)
        };
        (Library::load(&path)?, Some(path))
    } else if let Some(rel) = &project.library {
        let path = base.join(rel);
        (Library::load(&path)?, Some(path))
    } else {
        let sibling = base.join("library.yaml");
        if sibling.exists() {
            (Library::load(&sibling)?, Some(sibling))
        } else {
            (Library::embedded(), None)
        }
    };

    Ok(Loaded {
        project,
        library,
        project_path,
        library_path,
    })
}

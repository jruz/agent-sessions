use std::path;

pub struct Output {
    pub diagnostics: Vec<String>,
    pub success: bool,
    pub text: String,
}

pub fn normalize_path(path: &path::Path) -> path::PathBuf {
    let mut normalized = path::PathBuf::new();
    for component in path.components() {
        match component {
            path::Component::ParentDir => {
                normalized.pop();
            }
            path::Component::CurDir => (),
            path::Component::Prefix(_) | path::Component::RootDir | path::Component::Normal(_) => {
                let part = component.as_os_str();
                normalized.push(part);
            }
        }
    }
    normalized
}

pub fn path_text(path: &path::Path) -> String {
    format!("\"{}\"", path.to_string_lossy().escape_debug())
}

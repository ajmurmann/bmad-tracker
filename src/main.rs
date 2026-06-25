mod parser;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use parser::{
    apply_epic_title_sync, apply_story_deletions, apply_story_updates, ensure_priority_comment,
    parse_stories, Epic, ParsedFile, Story,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

struct Project {
    name: String,
    path: PathBuf,
    /// `Some(reason)` if the file couldn't be resolved at startup. The project
    /// stays in the list (keeping every project's id stable) but is unavailable.
    error: Option<String>,
}

struct AppState {
    projects: Vec<Project>,
    write_lock: Mutex<()>,
}

#[derive(Serialize)]
struct ProjectInfo {
    id: usize,
    name: String,
    path: String,
    available: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct ProjectQuery {
    #[serde(default)]
    project: usize,
}

#[derive(Serialize)]
struct BoardResponse {
    hash: String,
    epics: Vec<Epic>,
    stories: Vec<Story>,
}

#[derive(Deserialize)]
struct StoryRef {
    epic_number: u32,
    story_number: u32,
}

#[derive(Deserialize)]
struct BoardUpdate {
    hash: String,
    epics: Vec<Epic>,
    stories: Vec<Story>,
    #[serde(default)]
    deletions: Vec<StoryRef>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

fn compute_hash(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

async fn serve_index() -> Html<&'static str> {
    Html(include_str!("static/index.html"))
}

async fn serve_favicon() -> impl IntoResponse {
    (
        [("content-type", "image/svg+xml; charset=utf-8")],
        include_str!("static/favicon.svg"),
    )
}

async fn get_projects(State(state): State<Arc<AppState>>) -> Json<Vec<ProjectInfo>> {
    Json(
        state
            .projects
            .iter()
            .enumerate()
            .map(|(id, p)| ProjectInfo {
                id,
                name: p.name.clone(),
                path: p.path.display().to_string(),
                available: p.error.is_none(),
                error: p.error.clone(),
            })
            .collect(),
    )
}

fn project_path(
    state: &AppState,
    id: usize,
) -> Result<&PathBuf, (StatusCode, Json<ErrorResponse>)> {
    let project = state.projects.get(id).ok_or((
        StatusCode::NOT_FOUND,
        Json(ErrorResponse {
            error: format!("unknown project id {id}"),
        }),
    ))?;
    if let Some(reason) = &project.error {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: format!("project '{}' is unavailable: {reason}", project.name),
            }),
        ));
    }
    Ok(&project.path)
}

async fn get_board(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ProjectQuery>,
) -> Result<Json<BoardResponse>, (StatusCode, Json<ErrorResponse>)> {
    let file_path = project_path(&state, query.project)?;
    let content = tokio::fs::read_to_string(file_path)
        .await
        .map_err(|e| server_error(format!("failed to read file: {e}")))?;

    let hash = compute_hash(&content);
    let parsed = ParsedFile::parse(&content)
        .map_err(|e| server_error(format!("failed to parse file: {e}")))?;
    let stories = parse_stories(&content);

    Ok(Json(BoardResponse {
        hash,
        epics: parsed.epics,
        stories,
    }))
}

async fn put_board(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ProjectQuery>,
    Json(request): Json<BoardUpdate>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorResponse>)> {
    let file_path = project_path(&state, query.project)?;
    let _lock = state.write_lock.lock().await;

    let content = tokio::fs::read_to_string(file_path)
        .await
        .map_err(|e| server_error(format!("failed to read file: {e}")))?;

    let current_hash = compute_hash(&content);
    if current_hash != request.hash {
        return Err((
            StatusCode::CONFLICT,
            Json(ErrorResponse {
                error: "file was modified externally — reload and retry".to_string(),
            }),
        ));
    }

    let mut parsed = ParsedFile::parse(&content)
        .map_err(|e| server_error(format!("failed to parse file: {e}")))?;

    parsed.postamble = apply_story_updates(&parsed.postamble, &request.stories);
    let deletion_pairs: Vec<(u32, u32)> = request
        .deletions
        .iter()
        .map(|d| (d.epic_number, d.story_number))
        .collect();
    parsed.postamble = apply_story_deletions(&parsed.postamble, &deletion_pairs);
    parsed.postamble = apply_epic_title_sync(&parsed.postamble, &request.epics);
    parsed.epics = request.epics;

    let new_content = ensure_priority_comment(&parsed.render());

    tokio::fs::write(file_path, &new_content)
        .await
        .map_err(|e| server_error(format!("failed to write file: {e}")))?;

    let new_hash = compute_hash(&new_content);
    let stories = parse_stories(&new_content);

    Ok(Json(BoardResponse {
        hash: new_hash,
        epics: parsed.epics,
        stories,
    }))
}

fn server_error(msg: String) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse { error: msg }),
    )
}

/// BMAD scaffolding directories that say nothing about which project a file
/// belongs to. When an `epics.md` lives under them, we look further up for a
/// meaningful name.
const GENERIC_DIRS: &[&str] = &["_bmad-output", "planning-artifacts"];

/// Derive a display name for a project. A distinctive file stem (e.g.
/// `epics-graph-bootstrap-pilot`) is used as-is. A generic `epics.md` is named
/// after the nearest ancestor directory that isn't BMAD scaffolding — so
/// `…/podcaster/_bmad-output/planning-artifacts/epics.md` becomes `podcaster`.
fn project_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    if !stem.eq_ignore_ascii_case("epics") {
        return stem;
    }
    let mut dir = path.parent();
    while let Some(d) = dir {
        if let Some(name) = d.file_name() {
            let name = name.to_string_lossy();
            if !GENERIC_DIRS.iter().any(|g| name.eq_ignore_ascii_case(g)) {
                return name.to_string();
            }
        }
        dir = d.parent();
    }
    stem
}

/// Extract entries from a projects.txt: one path per line, blank lines and
/// `#` comments ignored.
fn parse_projects_list(content: &str) -> Vec<String> {
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false)
}

fn expand_tilde(entry: &str) -> PathBuf {
    if let Some(rest) = entry.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(entry)
}

fn load_projects(arg: &str) -> Vec<Project> {
    let arg_path = PathBuf::from(arg);

    // A markdown file is a single project; anything else is a projects list.
    if is_markdown(&arg_path) {
        let path = arg_path
            .canonicalize()
            .unwrap_or_else(|e| panic!("cannot resolve path '{arg}': {e}"));
        return vec![Project {
            name: project_name(&path),
            path,
            error: None,
        }];
    }

    let list_path = arg_path.canonicalize().unwrap_or_else(|e| {
        panic!(
            "cannot resolve '{arg}': {e}\n\
             Usage: bmad-tracker [path-to-epics.md | path-to-projects.txt]\n\
             (default: projects.txt in the current directory)"
        )
    });
    let content = std::fs::read_to_string(&list_path)
        .unwrap_or_else(|e| panic!("cannot read '{}': {e}", list_path.display()));
    let base = list_path.parent().expect("list file has a parent dir");

    let mut projects = Vec::new();
    for entry in parse_projects_list(&content) {
        let raw = expand_tilde(&entry);
        let resolved = if raw.is_absolute() {
            raw
        } else {
            base.join(raw)
        };
        match resolved.canonicalize() {
            Ok(path) => projects.push(Project {
                name: project_name(&path),
                path,
                error: None,
            }),
            // Keep unavailable entries in the list so project ids stay stable
            // and the missing file is surfaced in the UI rather than silently
            // dropped (which would shift every later project's id).
            Err(e) => {
                eprintln!("warning: '{entry}' is unavailable: {e}");
                projects.push(Project {
                    name: project_name(&resolved),
                    path: resolved,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    if projects.is_empty() {
        panic!(
            "no projects listed in '{}' — each line should be a path to an epics.md file",
            list_path.display()
        );
    }
    projects
}

#[tokio::main]
async fn main() {
    let arg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "projects.txt".to_string());

    let projects = load_projects(&arg);

    let state = Arc::new(AppState {
        projects,
        write_lock: Mutex::new(()),
    });

    let app = Router::new()
        .route("/", get(serve_index))
        .route("/favicon.svg", get(serve_favicon))
        .route("/favicon.ico", get(serve_favicon))
        .route("/api/projects", get(get_projects))
        .route("/api/board", get(get_board).put(put_board))
        .with_state(state.clone());

    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(3456);

    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("cannot bind to {addr}: {e} — is another instance running?"));

    eprintln!("BMAD Tracker: http://{addr}");
    for (id, p) in state.projects.iter().enumerate() {
        match &p.error {
            None => eprintln!("Project {id}: {} ({})", p.name, p.path.display()),
            Some(reason) => eprintln!(
                "Project {id}: {} — UNAVAILABLE: {reason} ({})",
                p.name,
                p.path.display()
            ),
        }
    }

    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_deterministic() {
        let h1 = compute_hash("hello world");
        let h2 = compute_hash("hello world");
        assert_eq!(h1, h2);
    }

    #[test]
    fn hash_changes_with_content() {
        let h1 = compute_hash("version 1");
        let h2 = compute_hash("version 2");
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_is_64_hex_chars() {
        let h = compute_hash("test");
        assert_eq!(h.len(), 64);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn projects_list_skips_blanks_and_comments() {
        let content = "# my projects\n\n  foo/epics.md  \n#disabled/epics.md\nbar.md\n";
        assert_eq!(parse_projects_list(content), vec!["foo/epics.md", "bar.md"]);
    }

    #[test]
    fn project_name_uses_parent_dir_for_generic_epics_md() {
        assert_eq!(project_name(Path::new("/home/me/my-app/epics.md")), "my-app");
        assert_eq!(project_name(Path::new("/home/me/my-app/Epics.md")), "my-app");
    }

    #[test]
    fn project_name_skips_bmad_scaffolding_dirs() {
        // The BMAD layout nests epics.md under _bmad-output/planning-artifacts,
        // so the immediate parent is generic — walk up to the project dir.
        assert_eq!(
            project_name(Path::new(
                "/Users/me/workspace/podcaster/_bmad-output/planning-artifacts/epics.md"
            )),
            "podcaster"
        );
    }

    #[test]
    fn project_name_uses_file_stem_otherwise() {
        assert_eq!(
            project_name(Path::new("/home/me/docs/tracker-epics.md")),
            "tracker-epics"
        );
        // A distinctive epics file keeps its stem even under scaffolding dirs.
        assert_eq!(
            project_name(Path::new(
                "/Users/me/baseline/_bmad-output/planning-artifacts/epics-graph-bootstrap-pilot.md"
            )),
            "epics-graph-bootstrap-pilot"
        );
    }

    #[test]
    fn markdown_detection() {
        assert!(is_markdown(Path::new("epics.md")));
        assert!(is_markdown(Path::new("a/b/Epics.MD")));
        assert!(is_markdown(Path::new("notes.markdown")));
        assert!(!is_markdown(Path::new("projects.txt")));
        assert!(!is_markdown(Path::new("projects")));
    }
}

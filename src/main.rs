mod parser;

use axum::{
    extract::State,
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
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

struct AppState {
    file_path: PathBuf,
    write_lock: Mutex<()>,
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

async fn get_board(
    State(state): State<Arc<AppState>>,
) -> Result<Json<BoardResponse>, (StatusCode, Json<ErrorResponse>)> {
    let content = tokio::fs::read_to_string(&state.file_path)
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
    Json(request): Json<BoardUpdate>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorResponse>)> {
    let _lock = state.write_lock.lock().await;

    let content = tokio::fs::read_to_string(&state.file_path)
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

    tokio::fs::write(&state.file_path, &new_content)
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

#[tokio::main]
async fn main() {
    let file_path = std::env::args()
        .nth(1)
        .expect("Usage: bmad-tracker <path-to-epics.md>");

    let file_path = PathBuf::from(&file_path)
        .canonicalize()
        .unwrap_or_else(|e| panic!("cannot resolve path '{file_path}': {e}"));

    let state = Arc::new(AppState {
        file_path: file_path.clone(),
        write_lock: Mutex::new(()),
    });

    let app = Router::new()
        .route("/", get(serve_index))
        .route("/api/board", get(get_board).put(put_board))
        .with_state(state);

    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(3456);

    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("cannot bind to {addr}: {e} — is another instance running?"));

    eprintln!("BMAD Tracker: http://{addr}");
    eprintln!("File: {}", file_path.display());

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
}

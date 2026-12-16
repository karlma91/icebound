mod boards;

use axum::{
    Json, Router,
    body::{Bytes, to_bytes},
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use boards::Boards;
use icebound::{
    map::SkateMap,
    race::{MAX_BYTES, Recording, verify_campaign, verify_community, verify_custom},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Semaphore;

#[derive(Clone)]
struct App {
    boards: Arc<Mutex<Boards>>,
    workers: Arc<Semaphore>,
}

#[derive(Debug)]
struct Error(StatusCode, &'static str);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
fn internal(e: impl std::fmt::Display) -> Error {
    eprintln!("Leaderboard error: {e}");
    Error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Leaderboard temporarily unavailable",
    )
}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        internal(e)
    }
}

impl App {
    async fn query<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Boards) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let db = self.boards.clone();
        tokio::task::spawn_blocking(move || {
            let mut boards = db.lock().map_err(internal)?;
            f(&mut boards)
        })
        .await
        .map_err(internal)?
    }
}

fn guest(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::COOKIE)?.to_str().ok()?;
    value
        .split(';')
        .find_map(|part| part.trim().strip_prefix("ice_guest="))
        .filter(|id| id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_owned)
}

async fn profile(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    let id = guest(&headers);
    let name = app.query(move |db| db.name(id.as_deref())).await?;
    Ok(Json(json!({"name":name})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
}

async fn join(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<Profile>,
) -> Result<Response, Error> {
    let name = input.name.trim().to_owned();
    if !(1..=20).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
    {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "Use 1-20 letters, numbers, spaces, - or _",
        ));
    }
    let old = guest(&headers);
    let (key, name) = app
        .query(move |db| {
            let key = if db.name(old.as_deref())?.is_some() {
                old.ok_or(Error(StatusCode::UNAUTHORIZED, "Choose a guest name"))?
            } else {
                let mut random = [0u8; 32];
                getrandom::fill(&mut random).map_err(internal)?;
                random.iter().map(|b| format!("{b:02x}")).collect()
            };
            db.rename(&key, &name)?;
            Ok((key, name))
        })
        .await?;
    let cookie = format!("ice_guest={key}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000");
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"name":name}))).into_response())
}

async fn upload(
    app: &App,
    request: Request,
    limit: usize,
) -> Result<(String, Bytes, tokio::sync::OwnedSemaphorePermit), Error> {
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        != Some("application/json")
    {
        return Err(Error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Expected application/json",
        ));
    }
    let login = Error(
        StatusCode::UNAUTHORIZED,
        "Choose a guest name before submitting",
    );
    let Some(key) = guest(request.headers()) else {
        return Err(login);
    };
    let key = app
        .query(move |db| {
            if db.name(Some(&key))?.is_none() {
                return Err(login);
            }
            Ok(key)
        })
        .await?;
    let permit = app.workers.clone().try_acquire_owned().map_err(|_| {
        Error(
            StatusCode::TOO_MANY_REQUESTS,
            "Verifier busy, retry in a moment",
        )
    })?;
    let bytes = tokio::time::timeout(
        Duration::from_secs(20),
        to_bytes(request.into_body(), limit),
    )
    .await
    .map_err(|_| Error(StatusCode::REQUEST_TIMEOUT, "Upload timed out"))?
    .map_err(|_| {
        Error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Recording too large or incomplete",
        )
    })?;
    Ok((key, bytes, permit))
}

async fn submit(State(app): State<App>, request: Request) -> Result<Json<Value>, Error> {
    let (key, bytes, permit) = upload(&app, request, MAX_BYTES).await?;
    let rejected = |reason| Error(StatusCode::UNPROCESSABLE_ENTITY, reason);
    let (recording, bytes) = tokio::task::spawn_blocking(move || {
        serde_json::from_slice::<Recording>(&bytes).map(|recording| (recording, bytes))
    })
    .await
    .map_err(internal)?
    .map_err(|_| rejected("invalid recording JSON"))?;
    // Community runs are checked against the server's own copy of the published map.
    let course = match recording.map_id() {
        id if id.starts_with("community-") => {
            let id = id.to_owned();
            Some(app.query(move |db| db.community_map(&id)).await?)
        }
        _ => None,
    };
    let verified = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        match course {
            Some(map) => verify_community(&map, recording),
            None => verify_campaign(recording),
        }
    })
    .await
    .map_err(internal)?
    .map_err(rejected)?;
    app.query(move |db| db.rank(&key, verified, &bytes))
        .await
        .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    map: SkateMap,
    recording: Recording,
}

async fn publish(State(app): State<App>, request: Request) -> Result<Json<Value>, Error> {
    let (key, bytes, permit) = upload(&app, request, MAX_BYTES + 3 * 1024 * 1024).await?;
    let (map, run) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Publication { map, recording } = serde_json::from_slice(&bytes).map_err(|_| {
            Error(
                StatusCode::BAD_REQUEST,
                "Expected a map and finish recording",
            )
        })?;
        let run = verify_custom(&map, recording)
            .map_err(|reason| Error(StatusCode::UNPROCESSABLE_ENTITY, reason))?;
        Ok::<_, Error>((map, run))
    })
    .await
    .map_err(internal)??;
    app.query(move |db| db.publish(&key, &map, &run))
        .await
        .map(Json)
}

async fn courses(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    let key = guest(&headers);
    app.query(move |db| db.courses(key.as_deref()))
        .await
        .map(Json)
}

async fn course(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, Error> {
    let data = app.query(move |db| db.course(&id)).await?;
    Ok(([(header::CONTENT_TYPE, "application/json")], data))
}

async fn board(
    State(app): State<App>,
    Path(course): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, Error> {
    let key = guest(&headers);
    app.query(move |db| db.list(&course, key.as_deref()))
        .await
        .map(Json)
}

async fn replay(State(app): State<App>, Path(id): Path<i64>) -> Result<impl IntoResponse, Error> {
    let data = app.query(move |db| db.replay(id)).await?;
    Ok(([(header::CONTENT_TYPE, "application/json")], data))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = env::var_os("ICEBOUND_WEB")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/web"));
    let html = fs::read_to_string(root.join("index.html"))?.replace(
        "<script src=\"icebound.js\">",
        "<script src=\"online.js\"></script>\n<script src=\"icebound.js\">",
    );
    let mut router = Router::new()
        .route("/api/guest", get(profile).post(join))
        .route("/api/runs", post(submit))
        .route("/api/courses", get(courses).post(publish))
        .route("/api/courses/{id}", get(course))
        .route("/api/boards/{course}", get(board))
        .route("/api/replays/{id}", get(replay))
        .layer(DefaultBodyLimit::max(1024));
    for (path, mime, contents) in [
        ("/", "text/html; charset=utf-8", html.into_bytes()),
        (
            "/online.js",
            "text/javascript",
            include_bytes!("online.js").to_vec(),
        ),
        ("/gl.js", "text/javascript", fs::read(root.join("gl.js"))?),
        (
            "/icebound.js",
            "text/javascript",
            fs::read(root.join("icebound.js"))?,
        ),
        (
            "/icebound.wasm",
            "application/wasm",
            fs::read(root.join("icebound.wasm"))?,
        ),
    ] {
        let bytes = Bytes::from(contents);
        router = router.route(
            path,
            get(move || async move { ([(header::CONTENT_TYPE, mime)], bytes) }),
        );
    }
    let db = env::var_os("ICEBOUND_DB").unwrap_or_else(|| "icebound.sqlite3".into());
    let app = router
        .with_state(App {
            boards: Arc::new(Mutex::new(Boards::new(rusqlite::Connection::open(db)?)?)),
            workers: Arc::new(Semaphore::new(2)),
        })
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ));
    let port = env::var("ICEBOUND_PORT")
        .unwrap_or_else(|_| "8080".into())
        .parse::<u16>()?;
    let host = match env::var("ICEBOUND_HOST") {
        Ok(host) => host.parse::<std::net::IpAddr>()?,
        Err(_) => std::net::Ipv4Addr::LOCALHOST.into(),
    };
    let socket = tokio::net::TcpListener::bind((host, port)).await?;
    println!("Icebound running at http://{}/", socket.local_addr()?);
    axum::serve(socket, app).await?;
    Ok(())
}

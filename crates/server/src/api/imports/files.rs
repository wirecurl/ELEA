//! The files a user uploads for an import: resumable uploads as in `/api/uploads`, into the directory of the import.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, ImportFile, ImportFilePage, Paging, UploadProblem};
use rusqlite::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::Window;
use crate::api::uploads::facts;
use crate::api::uploads::receive::{self, Append, Destination, Failure, Sender};
use crate::auth::Auth;
use crate::db::imports::{FileKind, NewFile};
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;
use crate::{db, imports};

/// The longest path of a file, in bytes.
const MAX_NAME: usize = 1024;
/// The most files one import takes; archives count once.
const MAX_FILES: u64 = 200_000;

#[utoipa::path(
    get,
    operation_id = "list_import_files",
    path = "/api/imports/{id}/files",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import"), Paging),
    responses(
        (status = OK, description = "The uploaded files in the order they were added", body = ImportFilePage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<ImportFilePage>, Error> {
    let window = Window::of(paging)?;
    let (files, has_more) = state
        .store()
        .read(move |conn| {
            db::imports::state_of(conn, auth.user, id)?;
            Ok::<_, Error>(db::imports::list_files(conn, id, window.offset, window.limit)?)
        })
        .await?;
    Ok(axum::Json(ImportFilePage { files, has_more }))
}

#[utoipa::path(
    post,
    operation_id = "add_import_file",
    path = "/api/imports/{id}/files",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The import"),
        ("Elea-Filename" = String, Header, description = "The path below what the user picked, `/` between its parts, percent-encoded UTF-8"),
        ("Elea-Created" = Option<String>, Header, description = "When the file was last changed, RFC 3339"),
        ("Upload-Complete" = String, Header, description = "`?1` when the body is the whole file, `?0` when the rest is appended"),
        ("Upload-Length" = Option<u64>, Header, description = "The whole file's size; needed with `Upload-Complete: ?0`"),
    ),
    request_body(content = String, content_type = "application/octet-stream", description = "The file, or its first part, usually none"),
    responses(
        (status = CREATED, description = "With `Upload-Complete: ?1`: the file. Otherwise an empty answer: `Location` is the file to append to, `Upload-Offset` how many bytes it holds. An import that was looked through takes files again and is looked through anew", body = ImportFile),
        (status = BAD_REQUEST, description = "`invalid_upload_header`, `upload_length_mismatch` (a problem body), or `invalid_request` when the body ended early", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_file_exists`, `import_too_many_files`, or `import_busy` when the import takes no files now", body = ErrorBody),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`: the file is larger than the server accepts", body = ErrorBody),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media_type` for a `Content-Encoding`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; try again after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(in crate::api) async fn add(
    State(state): State<AppState>,
    auth: Auth,
    Path(import): Path<Uuid>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let complete = receive::stated_complete(&headers)?;
    let name = facts::filename(&headers)?;
    let name = checked_name(&name).ok_or_else(|| facts::invalid(facts::FILENAME, "is not a relative path"))?;
    let modified_at = facts::created(&headers)?.map(OffsetDateTime::unix_timestamp);
    crate::api::uploads::reject_content_encoding(&headers)?;
    state.store().read(move |conn| db::imports::state_of(conn, auth.user, import).map(drop)).await?;
    let length = receive::announced(&state, &headers, complete, Sender::User)
        .await?
        .ok_or_else(|| Error::bad_request("invalid_upload_header", "the size of the file is missing"))?;
    let (file, now) = (Uuid::now_v7(), db::now());
    let path = state.storage().import_path(import, file);
    state.storage().begin_import(import).await?;
    state.storage().begin(&path).await?;
    let to = Destination::Import { import, file };
    let held = to.take(&state).await?;
    let added = {
        let name = name.clone();
        state
            .store()
            .write(move |tx| {
                take_files(tx, auth.user, import, now)?;
                if db::imports::file_count(tx, import)? >= MAX_FILES {
                    return Err(Error::conflict("import_too_many_files", "an import takes at most 200,000 files"));
                }
                let kind = kind_of(&name);
                db::imports::add_file(tx, import, &NewFile { id: file, kind, name: &name, length, modified_at }, now)
            })
            .await
    };
    if let Err(error) = added {
        state.storage().discard(&path).await?;
        return Err(error.into());
    }
    let received = receive::append(&state, held, to, 0, Some(length), body).await;
    if !complete {
        let (held, received) = received?;
        drop(held);
        let address = format!("/api/imports/{import}/files/{file}");
        return receive::created(&state, Sender::User, &address, received, db::imports::LIFETIME);
    }
    // The client learns no address to go on at, so a file that did not arrive whole is as if it never came.
    let failure = match received {
        Ok((held, received)) if received == length => {
            let answer = finish(&state, import, file).await?;
            drop(held);
            return Ok(receive::finished(StatusCode::CREATED, &answer));
        }
        Ok(_) => Failure::InconsistentLength,
        Err(failure) => failure,
    };
    to.discard(&state).await?;
    Err(failure)
}

#[utoipa::path(
    head,
    operation_id = "import_file_offset",
    path = "/api/imports/{id}/files/{file}",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import"), ("file" = Uuid, Path, description = "The file")),
    responses(
        (status = NO_CONTENT, description = "Where the upload stands", headers(
            ("Upload-Offset" = u64, description = "How many bytes arrived; the next append starts here"),
            ("Upload-Complete" = String, description = "`?1` once the file is whole"),
            ("Upload-Length" = u64, description = "The file's size"),
            ("Upload-Limit" = String, description = "`max-size` in bytes and `max-age`, the seconds until the import expires"),
        )),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found` or `import_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`upload_superseded`: a newer request for the file came in", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(in crate::api) async fn offset(
    State(state): State<AppState>,
    auth: Auth,
    Path((import, file)): Path<(Uuid, Uuid)>,
) -> Result<Response, Failure> {
    let to = Destination::Import { import, file };
    load(&state, auth, to, import, file).await?;
    drop(to.take(&state).await?);
    let (file, complete) = load(&state, auth, to, import, file).await?;
    receive::standing(&state, Sender::User, file.received_bytes, Some(file.bytes), complete, db::imports::LIFETIME)
}

#[utoipa::path(
    patch,
    operation_id = "append_import_file",
    path = "/api/imports/{id}/files/{file}",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The import"),
        ("file" = Uuid, Path, description = "The file"),
        ("Upload-Offset" = u64, Header, description = "Where these bytes start; must be the file's offset"),
        ("Upload-Complete" = String, Header, description = "`?1` when these are the file's last bytes, else `?0`"),
        ("Upload-Length" = Option<u64>, Header, description = "The whole file's size"),
    ),
    request_body(content = String, content_type = "application/partial-upload", description = "The next bytes of the file"),
    responses(
        (status = CREATED, description = "With `Upload-Complete: ?1`: the file, which arrived whole", body = ImportFile),
        (status = NO_CONTENT, description = "The bytes are stored; `Upload-Offset` says how many there are now"),
        (status = BAD_REQUEST, description = "`invalid_upload_header`; `upload_length_mismatch` (a problem body) when lengths disagree; `invalid_request` when the body ended early, which keeps the bytes that arrived", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found` or `import_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`upload_offset_mismatch` (a problem body with `expected-offset`) or `upload_superseded`: a newer request for the file came in", body = UploadProblem),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media_type` without `Content-Type: application/partial-upload` or with a `Content-Encoding`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; what arrived is kept, go on after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(in crate::api) async fn append_to(
    State(state): State<AppState>,
    auth: Auth,
    Path((import, file)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let append = Append::read(&headers)?;
    let to = Destination::Import { import, file };
    // Only the owner may take the upload over from a request that is writing to it.
    load(&state, auth, to, import, file).await?;
    let held = to.take(&state).await?;
    let (stored, complete) = load(&state, auth, to, import, file).await?;
    if complete {
        append.repeats(stored.received_bytes, &body)?;
        return Ok(receive::finished(StatusCode::CREATED, &stored));
    }
    let (held, received) = append.store(&state, held, to, stored.received_bytes, Some(stored.bytes), body).await?;
    if !append.complete {
        drop(held);
        return Ok(receive::stored(received));
    }
    let answer = finish(&state, import, file).await?;
    drop(held);
    Ok(receive::finished(StatusCode::CREATED, &answer))
}

#[utoipa::path(
    delete,
    operation_id = "delete_import_file",
    path = "/api/imports/{id}/files/{file}",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import"), ("file" = Uuid, Path, description = "The file")),
    responses(
        (status = NO_CONTENT, description = "The file is gone from the import, which is looked through anew if it was before; a request still writing to it is stopped"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found` or `import_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` when the files of the import are in use, or `upload_superseded`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Path((import, file)): Path<(Uuid, Uuid)>,
) -> Result<Response, Failure> {
    let to = Destination::Import { import, file };
    load(&state, auth, to, import, file).await?;
    let held = to.take(&state).await?;
    let now = db::now();
    state.store().write(move |tx| take_files(tx, auth.user, import, now)).await?;
    to.discard(&state).await?;
    drop(held);
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Opens the import for a change of its files.
fn take_files(conn: &Connection, user: Uuid, import: Uuid, now: i64) -> Result<(), Error> {
    let state = db::imports::state_of(conn, user, import)?;
    let is_on_server = db::imports::folder(conn, import)?.is_some();
    if is_on_server || !super::takes_files(state, db::imports::started(conn, import)?) {
        return Err(super::busy());
    }
    db::imports::collect(conn, import, now)?;
    Ok(())
}

async fn load(
    state: &AppState,
    auth: Auth,
    to: Destination,
    import: Uuid,
    file: Uuid,
) -> Result<(ImportFile, bool), Error> {
    state
        .store()
        .read(move |conn| {
            db::imports::state_of(conn, auth.user, import)?;
            db::imports::file(conn, import, file)?.ok_or_else(|| to.not_found())
        })
        .await
}

async fn finish(state: &AppState, import: Uuid, file: Uuid) -> Result<ImportFile, Error> {
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            db::imports::complete_file(tx, import, file, now)?;
            db::imports::file(tx, import, file)?
                .map(|(file, _)| file)
                .ok_or_else(|| Error::not_found("import_file_not_found"))
        })
        .await
}

/// The path with single slashes between its parts; `None` when it is empty, too long or leads elsewhere. It only
/// names the file and is never opened.
fn checked_name(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let name = parts.join("/");
    let valid = !parts.contains(&"..") && (1..=MAX_NAME).contains(&name.len()) && !name.chars().any(char::is_control);
    valid.then_some(name)
}

/// An archive picked by itself or lying in the picked folder is opened; one deeper in a folder is a file like others.
fn kind_of(name: &str) -> FileKind {
    if imports::is_opened(name) && name.matches('/').count() <= 1 { FileKind::Archive } else { FileKind::File }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, StatusCode, header};
    use serde_json::{Value, json};

    use super::{FileKind, checked_name, kind_of};
    use crate::imports::tests::{import, show};
    use crate::testing::{Session, TestApp, TestResponse, request};

    fn header(response: &TestResponse, name: &str) -> String {
        response.headers.get(name).map_or_else(String::new, |value| value.to_str().expect("ASCII").to_owned())
    }

    async fn whole(app: &TestApp, session: &Session, import: &str, name: &str, bytes: Vec<u8>) -> TestResponse {
        let length = bytes.len().to_string();
        app.send(
            request(Method::POST, &format!("/api/imports/{import}/files"))
                .session(session)
                .header("Elea-Filename", name)
                .header("Upload-Complete", "?1")
                .header(header::CONTENT_LENGTH, length)
                .body("application/octet-stream", bytes),
        )
        .await
    }

    async fn begin(app: &TestApp, session: &Session, import: &str, name: &str, length: usize) -> TestResponse {
        app.send(
            request(Method::POST, &format!("/api/imports/{import}/files"))
                .session(session)
                .header("Elea-Filename", name)
                .header("Upload-Complete", "?0")
                .header("Upload-Length", length.to_string())
                .body("application/octet-stream", Body::empty()),
        )
        .await
    }

    async fn append(
        app: &TestApp,
        session: &Session,
        location: &str,
        offset: usize,
        complete: bool,
        bytes: &[u8],
    ) -> TestResponse {
        app.send(
            request(Method::PATCH, location)
                .session(session)
                .header("Upload-Offset", offset.to_string())
                .header("Upload-Complete", if complete { "?1" } else { "?0" })
                .body("application/partial-upload", bytes.to_vec()),
        )
        .await
    }

    async fn files(app: &TestApp, session: &Session, import: &str) -> Value {
        app.send(request(Method::GET, &format!("/api/imports/{import}/files")).session(session).empty()).await.json()
    }

    #[test]
    fn names_are_relative_paths() {
        assert_eq!(checked_name("Takeout//Fotos von 2019/./a.jpg").as_deref(), Some("Takeout/Fotos von 2019/a.jpg"));
        assert_eq!(checked_name("/etc/passwd").as_deref(), Some("etc/passwd"));
        for refused in ["", "/", ".", "../a.jpg", "a/../../b", "a\0b", "a\nb", &"a".repeat(1025)] {
            assert_eq!(checked_name(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn archives_are_opened_only_where_the_user_picked_them() {
        for archive in ["takeout-1-001.zip", "TAKEOUT.ZIP", "Downloads/takeout-001.tgz", "a.tar.gz"] {
            assert_eq!(kind_of(archive), FileKind::Archive, "{archive}");
        }
        for file in ["a.jpg", "disk/backup/old.zip", "zip", "a.zip.json"] {
            assert_eq!(kind_of(file), FileKind::File, "{file}");
        }
    }

    #[tokio::test]
    async fn a_file_arrives_in_parts_that_go_on_after_a_break() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let import = import(&app, &anna).await;

        let created = begin(&app, &anna, &import, "takeout%20001.zip", 6).await;
        assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
        let location = header(&created, "location");
        assert!(location.starts_with(&format!("/api/imports/{import}/files/")), "{location}");
        assert_eq!(header(&created, "upload-limit"), "max-size=1073741824, max-age=1209600");
        assert_eq!(append(&app, &anna, &location, 0, false, b"abc").await.status, StatusCode::NO_CONTENT);

        // The page was closed; the file is found again by its name and size.
        let listed = files(&app, &anna, &import).await;
        assert_eq!(listed["files"][0]["name"], "takeout 001.zip");
        assert_eq!((&listed["files"][0]["bytes"], &listed["files"][0]["receivedBytes"]), (&json!(6), &json!(3)));
        let at = app.send(request(Method::HEAD, &location).session(&anna).empty()).await;
        assert_eq!((header(&at, "upload-offset"), header(&at, "upload-complete")), ("3".to_owned(), "?0".to_owned()));
        assert_eq!(append(&app, &anna, &location, 2, true, b"cdef").await.error(), "upload_offset_mismatch");
        let last = append(&app, &anna, &location, 3, true, b"def").await;
        assert_eq!((last.status, header(&last, "upload-complete")), (StatusCode::CREATED, "?1".to_owned()));
        assert_eq!(last.json()["receivedBytes"], 6);

        // The answer got lost, so the client asks again.
        assert_eq!(append(&app, &anna, &location, 6, true, b"").await.json(), last.json());
        let shown = show(&app, &anna, &import).await.json();
        assert_eq!(shown["files"], json!({ "count": 1, "complete": 1, "scanned": 0, "bytes": 6, "receivedBytes": 6 }));
        let file = listed["files"][0]["id"].as_str().expect("id").parse().expect("id");
        let path = app.state().storage().import_path(import.parse().expect("id"), file);
        assert_eq!(std::fs::read(path).expect("the staged file"), b"abcdef");
    }

    #[tokio::test]
    async fn a_small_file_arrives_in_one_request() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let import = import(&app, &anna).await;

        assert_eq!(whole(&app, &anna, &import, "Urlaub/a.jpg", b"abc".to_vec()).await.status, StatusCode::CREATED);
        assert_eq!(whole(&app, &anna, &import, "Urlaub/empty.jpg", Vec::new()).await.status, StatusCode::CREATED);

        let again = whole(&app, &anna, &import, "Urlaub/a.jpg", b"abc".to_vec()).await;
        assert_eq!((again.status, again.error()), (StatusCode::CONFLICT, "import_file_exists".to_owned()));
        let nameless = whole(&app, &anna, &import, "..%2F..%2Fsecret.key", b"abc".to_vec()).await;
        assert_eq!((nameless.status, nameless.error()), (StatusCode::BAD_REQUEST, "invalid_upload_header".to_owned()));
        assert_eq!(show(&app, &anna, &import).await.json()["files"]["complete"], 2);
        let dir = app.state().storage().imports_dir().join(&import);
        assert_eq!(std::fs::read_dir(dir).expect("the import's directory").count(), 2);
    }

    #[tokio::test]
    async fn a_whole_file_that_is_shorter_than_said_leaves_nothing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let import = import(&app, &anna).await;

        let short = app
            .send(
                request(Method::POST, &format!("/api/imports/{import}/files"))
                    .session(&anna)
                    .header("Elea-Filename", "a.jpg")
                    .header("Upload-Complete", "?1")
                    .header("Upload-Length", "9")
                    .body("application/octet-stream", b"abc".to_vec()),
            )
            .await;

        assert_eq!((short.status, short.error()), (StatusCode::BAD_REQUEST, "upload_length_mismatch".to_owned()));
        assert_eq!(files(&app, &anna, &import).await["files"], json!([]));
        assert_eq!(std::fs::read_dir(app.state().storage().imports_dir().join(&import)).expect("dir").count(), 0);
    }

    #[tokio::test]
    async fn nobody_else_reaches_the_import_or_its_files() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", true).await;
        let ben = app.sign_up("ben", true).await;
        let import = import(&app, &anna).await;
        let location = header(&begin(&app, &anna, &import, "a.zip", 3).await, "location");

        for (method, uri) in [
            (Method::GET, format!("/api/imports/{import}")),
            (Method::DELETE, format!("/api/imports/{import}")),
            (Method::GET, format!("/api/imports/{import}/files")),
            (Method::DELETE, location.clone()),
        ] {
            let refused = app.send(request(method.clone(), &uri).session(&ben).empty()).await;
            assert_eq!(
                (refused.status, refused.error()),
                (StatusCode::NOT_FOUND, "import_not_found".to_owned()),
                "{uri}"
            );
        }
        let head = app.send(request(Method::HEAD, &location).session(&ben).empty()).await;
        assert_eq!(head.status, StatusCode::NOT_FOUND);
        assert_eq!(append(&app, &ben, &location, 0, true, b"abc").await.error(), "import_not_found");
        assert_eq!(whole(&app, &ben, &import, "b.jpg", b"abc".to_vec()).await.error(), "import_not_found");
        assert_eq!(
            app.send(request(Method::GET, "/api/imports").session(&ben).empty()).await.json()["imports"],
            json!([])
        );
        assert_eq!(append(&app, &anna, &location, 0, true, b"abc").await.status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn files_are_refused_when_they_would_fill_the_disk_and_removed_when_asked() {
        let free = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(100 << 30));
        let app = TestApp::with_free_space(std::sync::Arc::clone(&free));
        let anna = app.sign_up("anna", false).await;
        let import = import(&app, &anna).await;
        let location = header(&begin(&app, &anna, &import, "a.zip", 3).await, "location");
        free.store(1 << 30, std::sync::atomic::Ordering::SeqCst);

        assert_eq!(begin(&app, &anna, &import, "b.zip", 3).await.error(), "insufficient_storage");
        assert_eq!(append(&app, &anna, &location, 0, true, b"abc").await.error(), "insufficient_storage");
        let removed = app.send(request(Method::DELETE, &location).session(&anna).empty()).await;
        assert_eq!(removed.status, StatusCode::NO_CONTENT);

        assert_eq!(files(&app, &anna, &import).await["files"], json!([]));
        assert_eq!(std::fs::read_dir(app.state().storage().imports_dir().join(&import)).expect("dir").count(), 0);
    }
}

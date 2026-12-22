use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use elea_protocol::{
    ErrorBody, Passkey, PasskeyCreate, PasskeyRegistration, PasskeySignIn, PasskeySignInStart, PasskeyUpdate,
    PasswordConfirmation,
};
use uuid::Uuid;
use webauthn_rs::prelude::WebauthnError;

use super::me::{check_current_password, last_sign_in_method};
use super::user_agent;
use crate::auth::passkey::{self, MOST_PER_USER};
use crate::auth::throttle::Key;
use crate::auth::token::Token;
use crate::auth::{self, Auth, Credential, session_cookie_header};
use crate::db::passkeys::NewPasskey;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;
use crate::{db, validate};

fn challenge_expired() -> Error {
    Error::gone("passkey_challenge_expired", "the challenge is unknown, used or expired; start again")
}

fn not_found() -> Error {
    Error::not_found("passkey_not_found")
}

fn too_many() -> Error {
    Error::conflict("too_many_passkeys", "a user has at most 10 passkeys")
}

/// The same answer for an unknown passkey, a disabled user and a signature that does not verify.
fn sign_in_rejected() -> Error {
    Error::client(StatusCode::UNAUTHORIZED, "passkey_rejected", "the passkey was not accepted")
}

/// The session or device a request comes from.
fn credential_id(auth: &Auth) -> Uuid {
    match auth.credential {
        Credential::Session(id) | Credential::Device(id) => id,
    }
}

#[utoipa::path(
    post,
    path = "/api/me/passkeys/confirmation",
    operation_id = "confirm_password_for_passkeys",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    request_body = PasswordConfirmation,
    responses(
        (status = NO_CONTENT, description = "Confirmed; for five minutes this session or device may start registering passkeys"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`wrong_password` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkeys_disabled`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn confirm(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    auth: Auth,
    Json(body): Json<PasswordConfirmation>,
) -> Result<StatusCode, Error> {
    state.passkeys().relying_party()?;
    check_current_password(&state, auth.user, body.password, peer).await?;
    state.passkeys().confirm_password(credential_id(&auth), Instant::now());
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/me/passkeys/registration",
    operation_id = "start_passkey_registration",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The options for `navigator.credentials.create()`", body = PasskeyRegistration),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`password_confirmation_required`: confirm the password first, unless the account has none; or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkeys_disabled`", body = ErrorBody),
        (status = CONFLICT, description = "`too_many_passkeys`", body = ErrorBody),
    )
)]
pub(super) async fn start_registration(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<axum::Json<PasskeyRegistration>, Error> {
    let relying_party = state.passkeys().relying_party()?;
    let now = Instant::now();
    let user = auth.user;
    let (me, has_password, existing) = state
        .store()
        .read(move |conn| {
            Ok::<_, Error>((
                db::users::me(conn, user)?,
                db::users::has_password(conn, user)?,
                db::passkeys::credential_ids(conn, user)?,
            ))
        })
        .await?;
    let me = me.ok_or_else(Error::unauthenticated)?;
    // An account without a password has none to confirm; its session is trusted as when it sets a first password.
    if has_password != Some(false) && !state.passkeys().password_confirmed(credential_id(&auth), now) {
        return Err(Error::client(
            StatusCode::FORBIDDEN,
            "password_confirmation_required",
            "confirm the password before registering a passkey",
        ));
    }
    if i64::try_from(existing.len()).is_ok_and(|count| count >= MOST_PER_USER) {
        return Err(too_many());
    }
    let (challenge, registration) = relying_party
        .start_passkey_registration(user, &me.username, &me.name, Some(existing))
        .map_err(Error::internal)?;
    let challenge_id = state.passkeys().open_registration(user, registration, now);
    Ok(axum::Json(PasskeyRegistration { challenge_id, options: passkey::creation_options(challenge) }))
}

#[utoipa::path(
    post,
    path = "/api/me/passkeys",
    operation_id = "create_passkey",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    request_body = PasskeyCreate,
    responses(
        (status = CREATED, description = "The passkey is registered", body = Passkey),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_passkey_name`, or `passkey_rejected`: the credential does not answer the challenge", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkeys_disabled`", body = ErrorBody),
        (status = CONFLICT, description = "`too_many_passkeys` or `passkey_exists`: this credential is registered already", body = ErrorBody),
        (status = GONE, description = "`passkey_challenge_expired`", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<PasskeyCreate>,
) -> Result<(StatusCode, axum::Json<Passkey>), Error> {
    let relying_party = state.passkeys().relying_party()?;
    let name = validate::display_name(&body.name, "invalid_passkey_name")?;
    let credential = passkey::attestation(&body.credential)?;
    let user = auth.user;
    let registration =
        state.passkeys().take_registration(body.challenge_id, user, Instant::now()).ok_or_else(challenge_expired)?;
    let registered = relying_party.finish_passkey_registration(&credential, &registration).map_err(|error| {
        tracing::info!(%user, %error, "refused a passkey registration");
        Error::bad_request("passkey_rejected", "the passkey does not answer the challenge")
    })?;
    let credential_id = registered.cred_id().clone();
    let record = serde_json::to_string(&registered).map_err(Error::internal)?;
    let now = db::now();
    let created = state
        .store()
        .write(move |tx| {
            if db::passkeys::count(tx, user)? >= MOST_PER_USER {
                return Err(too_many());
            }
            if db::passkeys::exists(tx, &credential_id)? {
                return Err(Error::conflict("passkey_exists", "this passkey is registered already"));
            }
            let new = NewPasskey { credential_id: &credential_id, credential: &record, name: &name };
            Ok(db::passkeys::create(tx, user, &new, now)?)
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(created)))
}

#[utoipa::path(
    get,
    path = "/api/me/passkeys",
    operation_id = "list_passkeys",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's passkeys, oldest first", body = [Passkey]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Passkey>>, Error> {
    let passkeys = state.store().read(move |conn| Ok::<_, Error>(db::passkeys::list(conn, auth.user)?)).await?;
    Ok(axum::Json(passkeys))
}

#[utoipa::path(
    patch,
    path = "/api/me/passkeys/{id}",
    operation_id = "update_passkey",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The passkey to rename")),
    request_body = PasskeyUpdate,
    responses(
        (status = OK, description = "The renamed passkey", body = Passkey),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_passkey_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkey_not_found`: the user has no such passkey", body = ErrorBody),
    )
)]
pub(super) async fn update(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Json(body): Json<PasskeyUpdate>,
) -> Result<axum::Json<Passkey>, Error> {
    let name = validate::display_name(&body.name, "invalid_passkey_name")?;
    let renamed =
        state.store().write(move |tx| Ok::<_, Error>(db::passkeys::rename(tx, id, auth.user, &name)?)).await?;
    renamed.map(axum::Json).ok_or_else(not_found)
}

#[utoipa::path(
    delete,
    path = "/api/me/passkeys/{id}",
    operation_id = "delete_passkey",
    tag = "passkeys",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The passkey to delete")),
    responses(
        (status = NO_CONTENT, description = "The passkey no longer signs in; sessions it started stay"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkey_not_found`: the user has no such passkey", body = ErrorBody),
        (status = CONFLICT, description = "`last_sign_in_method`: the account could not sign in without it, with \
          no password, other passkey or identity at an enabled provider", body = ErrorBody),
    )
)]
pub(super) async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    let deleted = state
        .store()
        .write(move |tx| {
            let deleted = db::passkeys::delete(tx, id, auth.user)?;
            if deleted && !db::users::can_sign_in(tx, auth.user)? {
                return Err(last_sign_in_method());
            }
            Ok(deleted)
        })
        .await?;
    if deleted { Ok(StatusCode::NO_CONTENT) } else { Err(not_found()) }
}

#[utoipa::path(
    post,
    path = "/api/auth/passkey/challenge",
    operation_id = "start_passkey_sign_in",
    tag = "auth",
    responses(
        (status = OK, description = "The options for `navigator.credentials.get()`", body = PasskeySignInStart),
        (status = NOT_FOUND, description = "`passkeys_disabled`", body = ErrorBody),
    )
)]
pub(super) async fn start_sign_in(State(state): State<AppState>) -> Result<axum::Json<PasskeySignInStart>, Error> {
    let (challenge, sign_in) =
        state.passkeys().relying_party()?.start_discoverable_authentication().map_err(Error::internal)?;
    let challenge_id = state.passkeys().open_sign_in(sign_in, Instant::now());
    Ok(axum::Json(PasskeySignInStart { challenge_id, options: passkey::request_options(challenge) }))
}

#[utoipa::path(
    post,
    path = "/api/auth/passkey",
    operation_id = "sign_in_with_passkey",
    tag = "auth",
    request_body = PasskeySignIn,
    responses(
        (status = NO_CONTENT, description = "Signed in; the session cookie is set"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`passkey_rejected`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`passkeys_disabled`", body = ErrorBody),
        (status = GONE, description = "`passkey_challenge_expired`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn sign_in(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<PasskeySignIn>,
) -> Result<(StatusCode, [(header::HeaderName, header::HeaderValue); 1]), Error> {
    let public_url = state.config().public_url.as_ref();
    if auth::is_cross_site(&headers, public_url) {
        return Err(Error::origin_not_allowed());
    }
    let relying_party = state.passkeys().relying_party()?;
    let credential = passkey::assertion(&body.credential)?;
    let sign_in = state.passkeys().take_sign_in(body.challenge_id, Instant::now()).ok_or_else(challenge_expired)?;
    let address = Key::address(peer.ip());
    let Ok((handle, credential_id)) = relying_party.identify_discoverable_authentication(&credential) else {
        state
            .throttle()
            .attempt(&[address], Instant::now())
            .map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
        return Err(sign_in_rejected());
    };
    let credential_id = credential_id.to_vec();
    let found = state.store().read(move |conn| Ok::<_, Error>(db::passkeys::find(conn, &credential_id)?)).await?;
    let mut keys = vec![address];
    keys.extend(found.as_ref().map(|found| Key::Username(found.username.clone())));
    state.throttle().attempt(&keys, Instant::now()).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let Some(found) = found.filter(|found| found.user == handle && !found.disabled) else {
        return Err(sign_in_rejected());
    };
    let mut stored: webauthn_rs::prelude::Passkey = serde_json::from_str(&found.credential).map_err(Error::internal)?;
    let result =
        relying_party.finish_discoverable_authentication_v2(&credential, sign_in, &stored).map_err(|error| {
            if matches!(error, WebauthnError::CredentialPossibleCompromise) {
                tracing::warn!(
                    passkey = %found.id,
                    user = %found.user,
                    "refused a passkey whose signature counter did not increase; the authenticator may have been cloned"
                );
            } else {
                tracing::info!(passkey = %found.id, %error, "refused a passkey sign-in");
            }
            sign_in_rejected()
        })?;
    // The library's record follows the signature counter and the backup state; it is written back when it changed.
    let changed = match stored.update_credential(&result) {
        Some(true) => Some(serde_json::to_string(&stored).map_err(Error::internal)?),
        Some(false) | None => None,
    };
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let user_agent = user_agent(&headers);
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            db::passkeys::record_use(tx, found.id, changed.as_deref(), now)?;
            db::sessions::create(tx, hash, found.user, user_agent.as_deref(), now)?;
            Ok::<_, Error>(())
        })
        .await?;
    state.throttle().succeeded(&keys);
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, session_cookie_header(&token, public_url))]))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use axum::http::{Method, StatusCode};
    use base64ct::{Base64UrlUnpadded, Encoding};
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use crate::auth::passkey::{CHALLENGE_LIFETIME, CONFIRMATION_LIFETIME};
    use crate::config::PublicUrl;
    use crate::testing::{PASSWORD, Session, TestApp, TestResponse, request};

    const ORIGIN: &str = "http://localhost";

    fn b64(bytes: &[u8]) -> String {
        Base64UrlUnpadded::encode_string(bytes)
    }

    fn unb64(value: &Value) -> Vec<u8> {
        Base64UrlUnpadded::decode_vec(value.as_str().expect("a string")).expect("base64url")
    }

    /// Minimal CBOR: the head of an item of `major` type with argument `value`.
    fn head(major: u8, value: usize) -> Vec<u8> {
        match u8::try_from(value) {
            Ok(small) if small < 24 => vec![major << 5 | small],
            Ok(byte) => vec![major << 5 | 0x18, byte],
            Err(_) => {
                let [high, low] = u16::try_from(value).expect("short").to_be_bytes();
                vec![major << 5 | 0x19, high, low]
            }
        }
    }

    fn cbor_bytes(bytes: &[u8]) -> Vec<u8> {
        [head(2, bytes.len()), bytes.to_vec()].concat()
    }

    fn cbor_text(text: &str) -> Vec<u8> {
        [head(3, text.len()), text.as_bytes().to_vec()].concat()
    }

    const UP: u8 = 0x01;
    const UV: u8 = 0x04;
    const BE: u8 = 0x08;
    const BS: u8 = 0x10;
    const AT: u8 = 0x40;

    /// A platform authenticator in software: one P-256 passkey that it keeps with its user handle, as a
    /// discoverable credential. The fields steer what it answers, for the failure paths.
    struct Authenticator {
        key: SigningKey,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        counter: u32,
        flags: u8,
        origin: String,
        rp_id: String,
    }

    impl Authenticator {
        fn new() -> Self {
            let mut secret = [0; 32];
            getrandom::fill(&mut secret).expect("random bytes");
            let mut credential_id = vec![0; 16];
            getrandom::fill(&mut credential_id).expect("random bytes");
            Self {
                key: SigningKey::from_slice(&secret).expect("a key"),
                credential_id,
                user_handle: Vec::new(),
                counter: 0,
                flags: UP | UV | BE | BS,
                origin: ORIGIN.to_owned(),
                rp_id: "localhost".to_owned(),
            }
        }

        fn client_data(&self, kind: &str, challenge: &Value) -> Vec<u8> {
            let challenge = challenge.as_str().expect("a challenge");
            json!({ "type": kind, "challenge": challenge, "origin": self.origin, "crossOrigin": false })
                .to_string()
                .into_bytes()
        }

        fn authenticator_data(&self, extra: u8) -> Vec<u8> {
            let rp_id_hash = Sha256::digest(self.rp_id.as_bytes());
            [rp_id_hash.as_slice(), &[self.flags | extra], &self.counter.to_be_bytes()].concat()
        }

        /// Answers `navigator.credentials.create()` with the options the server sent.
        fn create(&mut self, options: &Value) -> Value {
            self.user_handle = unb64(&options["user"]["id"]);
            let point = self.key.verifying_key().to_sec1_point(false);
            let cose_key = [
                head(5, 5),
                vec![0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21],
                cbor_bytes(point.x().expect("x")),
                vec![0x22],
                cbor_bytes(point.y().expect("y")),
            ]
            .concat();
            let length = u16::try_from(self.credential_id.len()).expect("short").to_be_bytes();
            let attested = [[0; 16].as_slice(), &length, &self.credential_id, &cose_key].concat();
            let auth_data = [self.authenticator_data(AT), attested].concat();
            let attestation_object = [
                head(5, 3),
                cbor_text("fmt"),
                cbor_text("none"),
                cbor_text("attStmt"),
                head(5, 0),
                cbor_text("authData"),
                cbor_bytes(&auth_data),
            ]
            .concat();
            json!({
                "id": b64(&self.credential_id),
                "clientDataJSON": b64(&self.client_data("webauthn.create", &options["challenge"])),
                "attestationObject": b64(&attestation_object),
            })
        }

        /// Answers `navigator.credentials.get()` with the options the server sent.
        fn get(&mut self, options: &Value) -> Value {
            self.counter += 1;
            let auth_data = self.authenticator_data(0);
            let client_data = self.client_data("webauthn.get", &options["challenge"]);
            let signed = [auth_data.as_slice(), &Sha256::digest(&client_data)].concat();
            let signature: Signature = self.key.sign(&signed);
            json!({
                "id": b64(&self.credential_id),
                "clientDataJSON": b64(&client_data),
                "authenticatorData": b64(&auth_data),
                "signature": b64(signature.to_der().as_bytes()),
                "userHandle": b64(&self.user_handle),
            })
        }
    }

    /// Changes an authenticator so that its answer must be refused.
    type Spoil = fn(&mut Authenticator, &Session);

    fn app() -> TestApp {
        TestApp::with(|config| config.public_url = Some(PublicUrl::parse(ORIGIN).expect("a valid URL")))
    }

    fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
        assert_eq!((response.status, response.error()), (status, code.to_owned()), "{:?}", response.body);
    }

    async fn confirm(app: &TestApp, session: &Session, password: &str) -> TestResponse {
        app.send(
            request(Method::POST, "/api/me/passkeys/confirmation")
                .session(session)
                .json(&json!({ "password": password })),
        )
        .await
    }

    async fn start_registration(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::POST, "/api/me/passkeys/registration").session(session).empty()).await
    }

    async fn finish_registration(
        app: &TestApp,
        session: &Session,
        challenge_id: &Value,
        credential: Value,
    ) -> TestResponse {
        let body = json!({ "challengeId": challenge_id, "name": " Firefox on Linux ", "credential": credential });
        app.send(request(Method::POST, "/api/me/passkeys").session(session).json(&body)).await
    }

    /// Confirms the password, registers `authenticator`'s passkey and returns the stored passkey.
    async fn register(app: &TestApp, session: &Session, authenticator: &mut Authenticator) -> Value {
        assert_eq!(confirm(app, session, PASSWORD).await.status, StatusCode::NO_CONTENT);
        let started = start_registration(app, session).await;
        assert_eq!(started.status, StatusCode::OK, "{:?}", started.body);
        let started = started.json();
        let credential = authenticator.create(&started["options"]);
        let response = finish_registration(app, session, &started["challengeId"], credential).await;
        assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
        response.json()
    }

    async fn start_sign_in(app: &TestApp) -> Value {
        let response = app.send(request(Method::POST, "/api/auth/passkey/challenge").empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    async fn finish_sign_in(app: &TestApp, challenge_id: &Value, credential: Value) -> TestResponse {
        let body = json!({ "challengeId": challenge_id, "credential": credential });
        app.send(request(Method::POST, "/api/auth/passkey").json(&body)).await
    }

    async fn sign_in(app: &TestApp, authenticator: &mut Authenticator) -> TestResponse {
        let started = start_sign_in(app).await;
        let credential = authenticator.get(&started["options"]);
        finish_sign_in(app, &started["challengeId"], credential).await
    }

    async fn list(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/me/passkeys").session(session).empty()).await.json()
    }

    async fn me(app: &TestApp, cookie: &str) -> TestResponse {
        app.send(request(Method::GET, "/api/me").header("cookie", cookie).empty()).await
    }

    #[tokio::test]
    async fn registers_a_passkey_and_signs_in_with_it() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();

        let passkey = register(&app, &anna, &mut authenticator).await;
        assert_eq!(passkey["name"], "Firefox on Linux");
        assert!(passkey["createdAt"].as_str().is_some_and(|time| time.ends_with('Z')));
        assert_eq!(passkey["lastUsedAt"], Value::Null);
        assert_eq!(authenticator.user_handle, Uuid::parse_str(&anna.id).expect("an id").as_bytes());

        let response = sign_in(&app, &mut authenticator).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert!(response.set_cookie().expect("cookie").contains("; HttpOnly; SameSite=Lax; Max-Age="));
        let signed_in = me(&app, &response.session_cookie().expect("cookie")).await;
        assert_eq!((signed_in.status, signed_in.json()["id"].as_str()), (StatusCode::OK, Some(anna.id.as_str())));
        let listed = list(&app, &anna).await;
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        assert!(listed[0]["lastUsedAt"].as_str().is_some());
        assert_eq!(app.query_i64("SELECT count(*) FROM passkeys WHERE credential LIKE '%\"counter\":1%'", []).await, 1);
        assert_eq!(sign_in(&app, &mut authenticator).await.status, StatusCode::NO_CONTENT, "the counter moved on");
    }

    #[tokio::test]
    async fn the_server_asks_for_a_discoverable_passkey_with_user_verification() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut first = Authenticator::new();
        register(&app, &anna, &mut first).await;

        let options = start_registration(&app, &anna).await.json()["options"].clone();

        assert_eq!(options["rp"], json!({ "id": "localhost", "name": "Elea" }));
        assert_eq!(options["user"]["name"], "anna");
        assert_eq!(options["user"]["displayName"], "anna");
        assert_eq!(
            options["authenticatorSelection"],
            json!({ "residentKey": "preferred", "requireResidentKey": false, "userVerification": "required" })
        );
        assert_eq!(options["attestation"], "none");
        assert_eq!(options["excludeCredentials"], json!([{ "type": "public-key", "id": b64(&first.credential_id) }]));
        assert!(
            options["pubKeyCredParams"]
                .as_array()
                .is_some_and(|params| params.contains(&json!({ "type": "public-key", "alg": -7 })))
        );
        let sign_in = start_sign_in(&app).await["options"].clone();
        assert_eq!(sign_in["rpId"], "localhost");
        assert_eq!(sign_in["userVerification"], "required");
        assert_eq!(sign_in.get("allowCredentials"), None);
    }

    #[tokio::test]
    async fn registering_needs_a_fresh_password_confirmation_of_this_session() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let other =
            Session { cookie: app.sign_in("anna", PASSWORD).await.session_cookie().expect("cookie"), ..anna.clone() };

        assert_error(&start_registration(&app, &anna).await, StatusCode::FORBIDDEN, "password_confirmation_required");
        assert_error(&confirm(&app, &anna, "wrong password").await, StatusCode::FORBIDDEN, "wrong_password");
        assert_error(&start_registration(&app, &anna).await, StatusCode::FORBIDDEN, "password_confirmation_required");

        assert_eq!(confirm(&app, &anna, PASSWORD).await.status, StatusCode::NO_CONTENT);
        assert_eq!(start_registration(&app, &anna).await.status, StatusCode::OK);
        assert_error(&start_registration(&app, &other).await, StatusCode::FORBIDDEN, "password_confirmation_required");

        let session = app.query_text("SELECT id FROM sessions ORDER BY id LIMIT 1").await;
        let long_ago = Instant::now().checked_sub(CONFIRMATION_LIFETIME).expect("an earlier instant");
        app.state().passkeys().confirm_password(session.parse().expect("an id"), long_ago);
        assert_error(&start_registration(&app, &anna).await, StatusCode::FORBIDDEN, "password_confirmation_required");
    }

    #[tokio::test]
    async fn an_account_without_a_password_registers_without_confirming_one() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        app.sql("UPDATE users SET password_hash = NULL", []).await;

        assert_eq!(start_registration(&app, &anna).await.status, StatusCode::OK);
        assert_error(&confirm(&app, &anna, PASSWORD).await, StatusCode::FORBIDDEN, "wrong_password");
    }

    #[tokio::test]
    async fn confirming_the_password_is_throttled() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        for _ in 0..6 {
            confirm(&app, &anna, "wrong password").await;
        }

        assert_error(&confirm(&app, &anna, PASSWORD).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }

    #[tokio::test]
    async fn a_registration_challenge_works_once_for_its_user_and_expires() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        confirm(&app, &anna, PASSWORD).await;
        let started = start_registration(&app, &anna).await.json();
        let mut authenticator = Authenticator::new();
        let credential = authenticator.create(&started["options"]);

        let as_ben = finish_registration(&app, &ben, &started["challengeId"], credential.clone()).await;
        assert_error(&as_ben, StatusCode::GONE, "passkey_challenge_expired");
        let replayed = finish_registration(&app, &anna, &started["challengeId"], credential).await;
        assert_error(&replayed, StatusCode::GONE, "passkey_challenge_expired");

        let user = Uuid::parse_str(&anna.id).expect("an id");
        let (challenge, state) = app
            .state()
            .passkeys()
            .relying_party()
            .expect("on")
            .start_passkey_registration(user, "anna", "anna", None)
            .expect("a challenge");
        let long_ago = Instant::now().checked_sub(CHALLENGE_LIFETIME).expect("an earlier instant");
        let id = app.state().passkeys().open_registration(user, state, long_ago);
        let options = serde_json::to_value(challenge.public_key).expect("options");
        let expired = finish_registration(&app, &anna, &json!(id), authenticator.create(&options)).await;
        assert_error(&expired, StatusCode::GONE, "passkey_challenge_expired");
        assert_eq!(app.query_i64("SELECT count(*) FROM passkeys", []).await, 0);
    }

    #[tokio::test]
    async fn refuses_a_registration_for_another_origin_or_relying_party_or_without_verification() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        confirm(&app, &anna, PASSWORD).await;

        for spoil in [
            (|authenticator: &mut Authenticator| authenticator.origin = "http://evil.localhost".to_owned())
                as fn(&mut Authenticator),
            |authenticator| authenticator.rp_id = "evil.example".to_owned(),
            |authenticator| authenticator.flags = UP,
        ] {
            let mut authenticator = Authenticator::new();
            spoil(&mut authenticator);
            let started = start_registration(&app, &anna).await.json();
            let credential = authenticator.create(&started["options"]);

            let response = finish_registration(&app, &anna, &started["challengeId"], credential).await;

            assert_error(&response, StatusCode::BAD_REQUEST, "passkey_rejected");
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM passkeys", []).await, 0);
    }

    #[tokio::test]
    async fn a_passkey_is_registered_once() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        confirm(&app, &ben, PASSWORD).await;
        let started = start_registration(&app, &ben).await.json();

        let response =
            finish_registration(&app, &ben, &started["challengeId"], authenticator.create(&started["options"])).await;

        assert_error(&response, StatusCode::CONFLICT, "passkey_exists");
    }

    #[tokio::test]
    async fn a_user_has_at_most_ten_passkeys() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        for _ in 0..9 {
            register(&app, &anna, &mut Authenticator::new()).await;
        }
        confirm(&app, &anna, PASSWORD).await;
        let started = start_registration(&app, &anna).await.json();
        register(&app, &anna, &mut Authenticator::new()).await;

        assert_error(&start_registration(&app, &anna).await, StatusCode::CONFLICT, "too_many_passkeys");
        let eleventh = Authenticator::new().create(&started["options"]);
        let response = finish_registration(&app, &anna, &started["challengeId"], eleventh).await;
        assert_error(&response, StatusCode::CONFLICT, "too_many_passkeys");
        assert_eq!(list(&app, &anna).await.as_array().map(Vec::len), Some(10));
    }

    #[tokio::test]
    async fn checks_the_fields_of_a_registration() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        confirm(&app, &anna, PASSWORD).await;
        let started = start_registration(&app, &anna).await.json();
        let credential = Authenticator::new().create(&started["options"]);
        let send = |body: Value| app.send(request(Method::POST, "/api/me/passkeys").session(&anna).json(&body));

        let blank = json!({ "challengeId": started["challengeId"], "name": " ", "credential": credential });
        assert_error(&send(blank).await, StatusCode::BAD_REQUEST, "invalid_passkey_name");
        let mut garbled = credential.clone();
        garbled["attestationObject"] = json!("not base64url!");
        let garbled = json!({ "challengeId": started["challengeId"], "name": "Key", "credential": garbled });
        assert_error(&send(garbled).await, StatusCode::BAD_REQUEST, "invalid_request");
        let mut extra = credential.clone();
        extra["transports"] = json!(["usb"]);
        let extra = json!({ "challengeId": started["challengeId"], "name": "Key", "credential": extra });
        assert_error(&send(extra).await, StatusCode::BAD_REQUEST, "invalid_request");

        let response = finish_registration(&app, &anna, &started["challengeId"], credential).await;
        assert_eq!(response.status, StatusCode::CREATED, "a refused body leaves the challenge");
    }

    #[tokio::test]
    async fn renames_and_deletes_only_the_users_own_passkeys() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let mut authenticator = Authenticator::new();
        let id = register(&app, &anna, &mut authenticator).await["id"].as_str().expect("an id").to_owned();
        let path = format!("/api/me/passkeys/{id}");
        let rename = |session: &Session, name: &str| {
            app.send(request(Method::PATCH, &path).session(session).json(&json!({ "name": name })))
        };

        assert_error(&rename(&ben, "Mine").await, StatusCode::NOT_FOUND, "passkey_not_found");
        assert_error(&rename(&anna, "\u{7}").await, StatusCode::BAD_REQUEST, "invalid_passkey_name");
        let renamed = rename(&anna, " Laptop ").await;
        assert_eq!((renamed.status, renamed.json()["name"].as_str()), (StatusCode::OK, Some("Laptop")));
        let session = sign_in(&app, &mut authenticator).await.session_cookie().expect("cookie");

        let delete = |session: &Session| app.send(request(Method::DELETE, &path).session(session).empty());
        assert_error(&delete(&ben).await, StatusCode::NOT_FOUND, "passkey_not_found");
        assert_eq!(delete(&anna).await.status, StatusCode::NO_CONTENT);
        assert_error(&delete(&anna).await, StatusCode::NOT_FOUND, "passkey_not_found");

        assert_eq!(list(&app, &anna).await, json!([]));
        assert_eq!(me(&app, &session).await.status, StatusCode::OK, "deleting a passkey keeps its sessions");
        assert_error(&sign_in(&app, &mut authenticator).await, StatusCode::UNAUTHORIZED, "passkey_rejected");
    }

    #[tokio::test]
    async fn a_sign_in_challenge_works_once_and_expires() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        let started = start_sign_in(&app).await;
        let credential = authenticator.get(&started["options"]);
        assert_eq!(
            finish_sign_in(&app, &started["challengeId"], credential.clone()).await.status,
            StatusCode::NO_CONTENT
        );

        let replayed = finish_sign_in(&app, &started["challengeId"], credential).await;
        assert_error(&replayed, StatusCode::GONE, "passkey_challenge_expired");

        let (challenge, state) = app
            .state()
            .passkeys()
            .relying_party()
            .expect("on")
            .start_discoverable_authentication()
            .expect("a challenge");
        let long_ago = Instant::now().checked_sub(CHALLENGE_LIFETIME).expect("an earlier instant");
        let id = app.state().passkeys().open_sign_in(state, long_ago);
        let options = serde_json::to_value(challenge.public_key).expect("options");
        let expired = finish_sign_in(&app, &json!(id), authenticator.get(&options)).await;
        assert_error(&expired, StatusCode::GONE, "passkey_challenge_expired");
        let unknown = finish_sign_in(&app, &json!(Uuid::now_v7()), authenticator.get(&options)).await;
        assert_error(&unknown, StatusCode::GONE, "passkey_challenge_expired");
    }

    #[tokio::test]
    async fn refuses_sign_ins_that_do_not_check_out() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        let copy = |counter: u32| {
            let mut copy = Authenticator { key: authenticator.key.clone(), counter, ..Authenticator::new() };
            copy.credential_id.clone_from(&authenticator.credential_id);
            copy.user_handle.clone_from(&authenticator.user_handle);
            copy
        };
        assert_eq!(sign_in(&app, &mut copy(1)).await.status, StatusCode::NO_CONTENT, "an unspoiled copy signs in");

        let spoilers: [(&str, Spoil); 6] = [
            ("another origin", |authenticator, _| authenticator.origin = "http://evil.localhost".to_owned()),
            ("another relying party", |authenticator, _| authenticator.rp_id = "evil.example".to_owned()),
            ("no user verification", |authenticator, _| authenticator.flags = UP | BE | BS),
            ("another user's handle", |authenticator, ben| {
                authenticator.user_handle = Uuid::parse_str(&ben.id).expect("an id").as_bytes().to_vec();
            }),
            ("an unknown credential", |authenticator, _| authenticator.credential_id = vec![7; 16]),
            ("another key", |authenticator, _| {
                authenticator.key = Authenticator::new().key;
            }),
        ];
        for (case, spoil) in spoilers {
            let mut spoiled = copy(10);
            spoil(&mut spoiled, &ben);

            let response = sign_in(&app, &mut spoiled).await;

            assert_error(&response, StatusCode::UNAUTHORIZED, "passkey_rejected");
            assert!(response.set_cookie().is_none(), "{case}");
        }
        assert_eq!(sign_in(&app, &mut copy(20)).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn refuses_a_passkey_whose_counter_went_back() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        assert_eq!(sign_in(&app, &mut authenticator).await.status, StatusCode::NO_CONTENT);
        authenticator.counter = 0;

        let response = sign_in(&app, &mut authenticator).await;

        assert_error(&response, StatusCode::UNAUTHORIZED, "passkey_rejected");
        let stored = app.query_text("SELECT credential FROM passkeys").await;
        assert!(stored.contains("\"counter\":1"), "the stored counter stays: {stored}");
    }

    #[tokio::test]
    async fn a_disabled_user_keeps_passkeys_that_cannot_sign_in() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;

        app.sql("UPDATE users SET disabled_at = unixepoch()", []).await;
        assert_error(&sign_in(&app, &mut authenticator).await, StatusCode::UNAUTHORIZED, "passkey_rejected");
        assert_eq!(app.query_i64("SELECT count(*) FROM passkeys", []).await, 1);

        app.sql("UPDATE users SET disabled_at = NULL", []).await;
        assert_eq!(sign_in(&app, &mut authenticator).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn changing_the_password_keeps_the_passkeys() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;

        let body = json!({ "currentPassword": PASSWORD, "newPassword": "a new password" });
        let changed = app.send(request(Method::POST, "/api/me/password").session(&anna).json(&body)).await;
        assert_eq!(changed.status, StatusCode::NO_CONTENT);

        assert_eq!(sign_in(&app, &mut authenticator).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn passkey_sign_ins_share_the_password_throttle() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        for _ in 0..6 {
            app.sign_in("anna", "wrong password").await;
        }

        let response = sign_in(&app, &mut authenticator).await;

        assert_error(&response, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }

    #[tokio::test]
    async fn unknown_passkeys_count_against_the_address() {
        let app = app();
        for _ in 0..21 {
            let mut stranger = Authenticator::new();
            stranger.user_handle = Uuid::now_v7().as_bytes().to_vec();
            sign_in(&app, &mut stranger).await;
        }
        app.sign_up("anna", false).await;

        assert_error(&app.sign_in("anna", PASSWORD).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }

    #[tokio::test]
    async fn another_site_cannot_sign_a_visitor_in() {
        let app = app();
        let anna = app.sign_up("anna", false).await;
        let mut authenticator = Authenticator::new();
        register(&app, &anna, &mut authenticator).await;
        let started = start_sign_in(&app).await;
        let body =
            json!({ "challengeId": started["challengeId"], "credential": authenticator.get(&started["options"]) });

        let response = app
            .send(request(Method::POST, "/api/auth/passkey").header("sec-fetch-site", "cross-site").json(&body))
            .await;

        assert_error(&response, StatusCode::FORBIDDEN, "origin_not_allowed");
    }

    #[tokio::test]
    async fn without_a_usable_public_url_passkeys_are_off() {
        for app in [
            TestApp::new(),
            TestApp::with(|config| config.public_url = Some(PublicUrl::parse("http://photos.lan").expect("a URL"))),
        ] {
            let anna = app.sign_up("anna", false).await;

            assert_eq!(app.send(request(Method::GET, "/api/server").empty()).await.json()["passkeys"], false);
            let off = |response: TestResponse| assert_error(&response, StatusCode::NOT_FOUND, "passkeys_disabled");
            off(confirm(&app, &anna, PASSWORD).await);
            off(start_registration(&app, &anna).await);
            off(app.send(request(Method::POST, "/api/auth/passkey/challenge").empty()).await);
            let credential = Authenticator::new().get(&json!({ "challenge": "AAAA" }));
            off(finish_sign_in(&app, &json!(Uuid::now_v7()), credential).await);
            assert_eq!(list(&app, &anna).await, json!([]));
        }
        let on = app();
        assert_eq!(on.send(request(Method::GET, "/api/server").empty()).await.json()["passkeys"], true);
    }
}

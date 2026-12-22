//! Apps sign in through the system browser: the app starts a sign-in, the person approves it on a page of the web app,
//! and the app trades the code the browser brought it for a device token.
//!
//! The page's requests are those of a web session, so they need one, follow its origin rules, and approving needs a
//! fresh confirmation like every other lasting way to sign in. A request token or code that opens nothing counts
//! against the client's address like a failed sign-in.

use std::net::IpAddr;
use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{
    AppSignInAnswer, AppSignInRequest, AppSignInStart, AppSignInStarted, DeviceCodeExchange, DeviceCreated, ErrorBody,
};

use super::oidc::web_session;
use crate::auth::Auth;
use crate::auth::app_sign_in::{Challenge, Grant, RedirectUri, Request, valid_state};
use crate::auth::throttle::Key;
use crate::auth::token::Token;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{db, validate};

fn not_found() -> Error {
    Error::not_found("app_sign_in_not_found")
}

/// The same answer for an unknown, used or expired code, a wrong verifier and a user disabled since approving.
fn invalid_code() -> Error {
    Error::bad_request("invalid_code", "the code is unknown, used or expired, or the verifier does not match")
}

#[utoipa::path(
    post,
    path = "/api/auth/app-sign-ins",
    operation_id = "start_app_sign_in",
    tag = "auth",
    request_body = AppSignInStart,
    responses(
        (status = OK, description = "Open the URL in the system browser. Once the person approves, the browser opens \
          the redirect URI with `code` and `state`; when they cancel, with `error=access_denied` and `state`. The \
          request waits ten minutes", body = AppSignInStarted),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_redirect_uri`, `invalid_state`, \
          `invalid_code_challenge` or `invalid_device_name`", body = ErrorBody),
    )
)]
pub(super) async fn start(
    State(state): State<AppState>,
    Json(body): Json<AppSignInStart>,
) -> Result<axum::Json<AppSignInStarted>, Error> {
    let redirect = RedirectUri::parse(&body.redirect_uri).ok_or_else(|| {
        Error::bad_request(
            "invalid_redirect_uri",
            "the redirect URI must be http://127.0.0.1 or http://[::1] with a port",
        )
    })?;
    if !valid_state(&body.state) {
        return Err(Error::bad_request("invalid_state", "the state is 1 to 256 visible ASCII characters"));
    }
    let challenge = Challenge::parse(&body.code_challenge).ok_or_else(|| {
        Error::bad_request("invalid_code_challenge", "the challenge is the unpadded base64url SHA-256 of the verifier")
    })?;
    let device_name = validate::display_name(&body.device_name, "invalid_device_name")?;
    let request = Request { redirect, state: body.state, challenge, device_name, platform: body.platform };
    let id = state.app_sign_ins().start(request, Instant::now()).map_err(Error::internal)?;
    let url = match &state.config().public_url {
        Some(public_url) => public_url.app_sign_in_url(&id),
        None => format!("app-sign-in?request={}", id.as_str()),
    };
    Ok(axum::Json(AppSignInStarted { url }))
}

/// The token of a waiting request. One that names none counts against the client's address.
fn waiting(state: &AppState, client: IpAddr, id: &str) -> Result<(Token, Request), Error> {
    let keys = [Key::address(client)];
    let now = Instant::now();
    state.throttle().check(&keys, now).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let found = Token::parse(id).and_then(|id| state.app_sign_ins().request(&id, now).map(|request| (id, request)));
    found.ok_or_else(|| {
        state.throttle().failed(&keys, now);
        not_found()
    })
}

#[utoipa::path(
    get,
    path = "/api/auth/app-sign-ins/{id}",
    operation_id = "show_app_sign_in",
    tag = "auth",
    security(("session" = [])),
    params(("id" = String, Path, description = "The `request` of the page's URL")),
    responses(
        (status = OK, description = "The app waiting to be signed in", body = AppSignInRequest),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`session_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`app_sign_in_not_found`: unknown, answered or expired", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<axum::Json<AppSignInRequest>, Error> {
    web_session(&auth)?;
    let (_, request) = waiting(&state, client, &id)?;
    Ok(axum::Json(AppSignInRequest { device_name: request.device_name, platform: request.platform }))
}

#[utoipa::path(
    post,
    path = "/api/auth/app-sign-ins/{id}/approval",
    operation_id = "approve_app_sign_in",
    tag = "auth",
    security(("session" = [])),
    params(("id" = String, Path, description = "The `request` of the page's URL")),
    responses(
        (status = OK, description = "Send the browser to the URL: the app's redirect URI with a code for a device of \
          this user, valid for a minute and once", body = AppSignInAnswer),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`: confirm with the password or at a linked provider \
          first; `origin_not_allowed`; or `session_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`app_sign_in_not_found`: unknown, answered or expired", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn approve(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<axum::Json<AppSignInAnswer>, Error> {
    let session = web_session(&auth)?;
    let (id, _) = waiting(&state, client, &id)?;
    let now = Instant::now();
    state.confirmations().require(session, now)?;
    let request = state.app_sign_ins().take(&id, now).ok_or_else(not_found)?;
    let grant = Grant {
        user: auth.user,
        challenge: request.challenge,
        device_name: request.device_name,
        platform: request.platform,
    };
    let code = state.app_sign_ins().grant(grant, now).map_err(Error::internal)?;
    let url = request.redirect.with(&[("code", code.as_str()), ("state", &request.state)]);
    Ok(axum::Json(AppSignInAnswer { url }))
}

#[utoipa::path(
    delete,
    path = "/api/auth/app-sign-ins/{id}",
    operation_id = "cancel_app_sign_in",
    tag = "auth",
    security(("session" = [])),
    params(("id" = String, Path, description = "The `request` of the page's URL")),
    responses(
        (status = OK, description = "Send the browser to the URL: the app's redirect URI with `error=access_denied`",
          body = AppSignInAnswer),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed` or `session_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`app_sign_in_not_found`: unknown, answered or expired", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn cancel(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<axum::Json<AppSignInAnswer>, Error> {
    web_session(&auth)?;
    let (id, _) = waiting(&state, client, &id)?;
    let request = state.app_sign_ins().take(&id, Instant::now()).ok_or_else(not_found)?;
    let url = request.redirect.with(&[("error", "access_denied"), ("state", &request.state)]);
    Ok(axum::Json(AppSignInAnswer { url }))
}

#[utoipa::path(
    post,
    path = "/api/auth/device/code",
    operation_id = "create_device_from_code",
    tag = "auth",
    request_body = DeviceCodeExchange,
    responses(
        (status = CREATED, description = "The app install is signed in; the token is shown only here", body = DeviceCreated),
        (status = BAD_REQUEST, description = "`invalid_request`, or `invalid_code`: unknown, used or expired, the \
          verifier does not match, or the user was disabled", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn create_device(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Json(body): Json<DeviceCodeExchange>,
) -> Result<(StatusCode, axum::Json<DeviceCreated>), Error> {
    let keys = [Key::address(client)];
    let now = Instant::now();
    state.throttle().attempt(&keys, now).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let grant = Token::parse(&body.code)
        .and_then(|code| state.app_sign_ins().redeem(&code, now))
        .filter(|grant| grant.challenge.verifies(&body.code_verifier))
        .ok_or_else(invalid_code)?;
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let created = db::now();
    let device_id = state
        .store()
        .write(move |tx| {
            if db::users::get(tx, grant.user)?.is_none_or(|user| user.disabled) {
                return Err(invalid_code());
            }
            Ok(db::devices::create(tx, hash, grant.user, &grant.device_name, grant.platform, created)?)
        })
        .await?;
    state.throttle().succeeded(&keys);
    Ok((StatusCode::CREATED, axum::Json(DeviceCreated { device_id, token: token.as_str().to_owned() })))
}

#[cfg(test)]
mod tests;

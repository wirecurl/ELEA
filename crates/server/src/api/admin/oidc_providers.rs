use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, OidcProvider, OidcProviderCreate, OidcProviderUpdate, OidcProviders};
use uuid::Uuid;

use crate::auth::Admin;
use crate::db;
use crate::db::oidc::Provider;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::oidc;
use crate::state::AppState;
use crate::validate;

const CLIENT_ID_MAX_LENGTH: usize = 255;
const CLIENT_SECRET_MAX_LENGTH: usize = 1024;

fn provider_not_found() -> Error {
    Error::not_found("oidc_provider_not_found")
}

fn public_url_missing() -> Error {
    Error::conflict("oidc_public_url_missing", "ELEA_PUBLIC_URL must be set for sign-in with a provider")
}

fn client_id(value: &str) -> Result<String, Error> {
    let id = value.trim();
    if id.is_empty() || id.len() > CLIENT_ID_MAX_LENGTH || id.chars().any(char::is_control) {
        return Err(Error::bad_request("invalid_oidc_client", "a client id has 1 to 255 characters"));
    }
    Ok(id.to_owned())
}

/// The secret as the provider shows it; only surrounding spaces from copying it are dropped.
fn client_secret(value: &str) -> Result<String, Error> {
    let secret = value.trim();
    if secret.is_empty() || secret.len() > CLIENT_SECRET_MAX_LENGTH || secret.chars().any(char::is_control) {
        return Err(Error::bad_request("invalid_oidc_client", "a client secret has 1 to 1024 characters"));
    }
    Ok(secret.to_owned())
}

#[utoipa::path(
    get,
    path = "/api/admin/oidc-providers",
    operation_id = "list_oidc_providers",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Every provider, oldest first, and the redirect URI to register", body = OidcProviders),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(State(state): State<AppState>, _: Admin) -> Result<axum::Json<OidcProviders>, Error> {
    let providers = state.store().read(|conn| Ok::<_, Error>(db::oidc::summaries(conn)?)).await?;
    let redirect_uri = state.config().public_url.as_ref().map(oidc::redirect_uri);
    Ok(axum::Json(OidcProviders { redirect_uri, providers }))
}

#[utoipa::path(
    post,
    path = "/api/admin/oidc-providers",
    operation_id = "create_oidc_provider",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = OidcProviderCreate,
    responses(
        (status = CREATED, description = "The new provider. The server read its discovery document and keys first",
          body = OidcProvider),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_oidc_name`, `invalid_oidc_issuer`, \
          `invalid_oidc_client`, `oidc_issuer_blocked`, `oidc_issuer_mismatch` or `oidc_unsupported`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_provider_exists`: a provider has this issuer already, or \
          `oidc_public_url_missing`: enabling needs `ELEA_PUBLIC_URL`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`oidc_unreachable`: no provider answered at the issuer URL", body = ErrorBody),
    )
)]
pub(in crate::api) async fn create(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<OidcProviderCreate>,
) -> Result<(StatusCode, axum::Json<OidcProvider>), Error> {
    let name = validate::display_name(&body.name, "invalid_oidc_name")?;
    let issuer = oidc::issuer(&body.issuer)?;
    let client_id = client_id(&body.client_id)?;
    let secret = client_secret(&body.client_secret)?;
    if body.enabled && state.config().public_url.is_none() {
        return Err(public_url_missing());
    }
    let known = oidc::discover(&issuer).await?;
    let id = Uuid::now_v7();
    let client_secret =
        state.secrets().seal(secret.into_bytes(), id.as_bytes().to_vec()).await.map_err(Error::internal)?;
    let provider = Provider { id, name, issuer: known.issuer.clone(), client_id, client_secret, enabled: body.enabled };
    let now = db::now();
    let summary = state
        .store()
        .write(move |tx| {
            if db::oidc::issuer_taken(tx, &provider.issuer)? {
                return Err(Error::conflict("oidc_provider_exists", "a provider has this issuer already"));
            }
            db::oidc::insert(tx, &provider, now)?;
            db::oidc::summary(tx, id)?.ok_or_else(|| Error::internal("the new provider disappeared"))
        })
        .await?;
    state.oidc().remember(id, known);
    Ok((StatusCode::CREATED, axum::Json(summary)))
}

#[utoipa::path(
    patch,
    path = "/api/admin/oidc-providers/{id}",
    operation_id = "update_oidc_provider",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The provider")),
    request_body = OidcProviderUpdate,
    responses(
        (status = OK, description = "The changed provider", body = OidcProvider),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_oidc_name` or `invalid_oidc_client`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_provider_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_public_url_missing`: enabling needs `ELEA_PUBLIC_URL`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<OidcProviderUpdate>,
) -> Result<axum::Json<OidcProvider>, Error> {
    let name = body.name.as_deref().map(|name| validate::display_name(name, "invalid_oidc_name")).transpose()?;
    let client_id = body.client_id.as_deref().map(client_id).transpose()?;
    let secret = body.client_secret.as_deref().map(client_secret).transpose()?;
    if body.enabled == Some(true) && state.config().public_url.is_none() {
        return Err(public_url_missing());
    }
    let sealed = match secret {
        Some(secret) => {
            Some(state.secrets().seal(secret.into_bytes(), id.as_bytes().to_vec()).await.map_err(Error::internal)?)
        }
        None => None,
    };
    let now = db::now();
    let summary = state
        .store()
        .write(move |tx| {
            let mut provider = db::oidc::get(tx, id)?.ok_or_else(provider_not_found)?;
            provider.name = name.unwrap_or(provider.name);
            provider.client_id = client_id.unwrap_or(provider.client_id);
            provider.client_secret = sealed.unwrap_or(provider.client_secret);
            provider.enabled = body.enabled.unwrap_or(provider.enabled);
            db::oidc::update(tx, &provider, now)?;
            db::oidc::summary(tx, id)?.ok_or_else(provider_not_found)
        })
        .await?;
    Ok(axum::Json(summary))
}

#[utoipa::path(
    delete,
    path = "/api/admin/oidc-providers/{id}",
    operation_id = "delete_oidc_provider",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The provider")),
    responses(
        (status = NO_CONTENT, description = "The provider is gone, with the identities linked to it"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`oidc_provider_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`oidc_provider_in_use`: an account signs in only with this provider; \
          disable it instead, or let the account set a password first", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    state
        .store()
        .write(move |tx| {
            if db::oidc::get(tx, id)?.is_none() {
                return Err(provider_not_found());
            }
            if db::oidc::sole_method_of(tx, id)? > 0 {
                return Err(Error::conflict("oidc_provider_in_use", "an account signs in only with this provider"));
            }
            db::oidc::delete(tx, id)?;
            Ok(())
        })
        .await?;
    state.oidc().forget(id);
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests;

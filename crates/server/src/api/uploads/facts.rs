//! What a client says about an uploaded file, read from the `Elea-*` request headers that both upload paths share.

use axum::http::HeaderMap;
use elea_protocol::{LibraryKind, ResourceRole};
use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::Error as ValueError;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::error::Error;
use crate::ingest::ClientFacts;

pub(super) const ROLE: &str = "elea-resource-role";
pub(super) const LOCAL_ID: &str = "elea-local-id";
pub(super) const CLOUD_ID: &str = "elea-cloud-id";
pub(in crate::api) const FILENAME: &str = "elea-filename";
pub(super) const CREATED: &str = "elea-created";
pub(super) const CAMERA_PHOTO: &str = "elea-camera-photo";
pub(super) const LIBRARY: &str = "elea-library";

/// Reads and checks the facts headers. The device is not among them: it comes from the bearer token.
pub(super) fn read(headers: &HeaderMap) -> Result<ClientFacts, Error> {
    let role = single(headers, ROLE)?.ok_or_else(|| invalid(ROLE, "is required"))?;
    let role = ResourceRole::deserialize(IntoDeserializer::<ValueError>::into_deserializer(role))
        .map_err(|_: ValueError| invalid(ROLE, "is not a resource role"))?;
    let created_at = created(headers)?;
    let camera_photo = single(headers, CAMERA_PHOTO)?.map(|value| boolean(CAMERA_PHOTO, value)).transpose()?;
    let library = single(headers, LIBRARY)?
        .map(|value| LibraryKind::deserialize(IntoDeserializer::<ValueError>::into_deserializer(value)))
        .transpose()
        .map_err(|_: ValueError| invalid(LIBRARY, "is not personal or shared"))?;
    let original_filename = single(headers, FILENAME)?.map(|value| percent_decoded(FILENAME, value)).transpose()?;
    Ok(ClientFacts {
        role,
        original_filename,
        created_at,
        device_local_id: single(headers, LOCAL_ID)?.map(str::to_owned),
        cloud_id: single(headers, CLOUD_ID)?.map(str::to_owned),
        immich: None,
        camera_photo,
        library,
    })
}

/// The name of a file, which the request must give.
pub fn filename(headers: &HeaderMap) -> Result<String, Error> {
    percent_decoded(FILENAME, single(headers, FILENAME)?.ok_or_else(|| invalid(FILENAME, "is required"))?)
}

pub(in crate::api) fn created(headers: &HeaderMap) -> Result<Option<OffsetDateTime>, Error> {
    single(headers, CREATED)?
        .map(|value| OffsetDateTime::parse(value, &Rfc3339).map_err(|_| invalid(CREATED, "is not an RFC 3339 time")))
        .transpose()
}

/// The value of a header that may appear once, as visible ASCII.
pub(super) fn single<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<Option<&'a str>, Error> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(invalid(name, "appears more than once"));
    }
    value.to_str().map(Some).map_err(|_| invalid(name, "is not visible ASCII"))
}

/// A structured-field boolean (RFC 9651): `?1` or `?0`.
pub(super) fn boolean(name: &'static str, value: &str) -> Result<bool, Error> {
    match value.trim() {
        "?1" => Ok(true),
        "?0" => Ok(false),
        _ => Err(invalid(name, "is not ?1 or ?0")),
    }
}

/// Percent-encoded UTF-8, as `encodeURIComponent` and `addingPercentEncoding` write it.
fn percent_decoded(name: &'static str, value: &str) -> Result<String, Error> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            let hex = bytes.get(index + 1..index + 3).and_then(|pair| std::str::from_utf8(pair).ok());
            let escaped = hex.filter(|pair| pair.bytes().all(|b| b.is_ascii_hexdigit()));
            let escaped = escaped.and_then(|pair| u8::from_str_radix(pair, 16).ok());
            decoded.push(escaped.ok_or_else(|| invalid(name, "has a malformed percent escape"))?);
            index += 3;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| invalid(name, "is not percent-encoded UTF-8"))
}

pub(in crate::api) fn invalid(name: &'static str, problem: &str) -> Error {
    Error::bad_request("invalid_upload_header", format!("the header {name} {problem}"))
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderName, HeaderValue};
    use elea_protocol::{LibraryKind, ResourceRole};
    use time::{Duration, OffsetDateTime};

    use super::read;
    use crate::error::Error;
    use crate::ingest::ClientFacts;

    fn headers(pairs: &[(&'static str, &[u8])]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for &(name, value) in pairs {
            map.append(HeaderName::from_static(name), HeaderValue::from_bytes(value).expect("header value"));
        }
        map
    }

    fn rejected(pairs: &[(&'static str, &[u8])]) -> String {
        match read(&headers(pairs)) {
            Err(Error::Client { code: "invalid_upload_header", message, .. }) => message.into_owned(),
            other => panic!("expected invalid_upload_header for {pairs:?}, got {other:?}"),
        }
    }

    #[test]
    fn reads_every_fact() {
        let facts = read(&headers(&[
            ("elea-resource-role", b"pairedVideo"),
            ("elea-local-id", b"6F2B1C3A-0000-4000-8000-000000000001/L0/001"),
            ("elea-cloud-id", b"cloud:1"),
            ("elea-filename", b"Ferien%20S%C3%BCd%2B%25.MOV"),
            ("elea-created", b"2024-06-10T08:15:30.25+02:00"),
            ("elea-camera-photo", b"?1"),
            ("elea-library", b"shared"),
        ]))
        .expect("valid");

        assert_eq!(
            facts,
            ClientFacts {
                role: ResourceRole::PairedVideo,
                original_filename: Some("Ferien Süd+%.MOV".to_owned()),
                created_at: Some(
                    OffsetDateTime::from_unix_timestamp(1_718_000_130).expect("time") + Duration::milliseconds(250)
                ),
                device_local_id: Some("6F2B1C3A-0000-4000-8000-000000000001/L0/001".to_owned()),
                cloud_id: Some("cloud:1".to_owned()),
                immich: None,
                camera_photo: Some(true),
                library: Some(LibraryKind::Shared),
            }
        );
    }

    #[test]
    fn needs_only_the_role() {
        let facts = read(&headers(&[("elea-resource-role", b"photo"), ("elea-camera-photo", b"?0")])).expect("valid");

        assert_eq!((facts.role, facts.camera_photo, facts.original_filename), (ResourceRole::Photo, Some(false), None));
        assert_eq!((facts.created_at, facts.device_local_id, facts.cloud_id), (None, None, None));
        assert_eq!(facts.library, None);
    }

    #[test]
    fn rejects_malformed_headers_naming_the_header() {
        let role = ("elea-resource-role", &b"photo"[..]);
        for (pairs, header) in [
            (vec![], "elea-resource-role"),
            (vec![("elea-resource-role", &b"Photo"[..])], "elea-resource-role"),
            (vec![("elea-resource-role", b"photo, video")], "elea-resource-role"),
            (vec![role, role], "elea-resource-role"),
            (vec![role, ("elea-created", b"2024-06-10 08:15:30")], "elea-created"),
            (vec![role, ("elea-created", b"1718000000")], "elea-created"),
            (vec![role, ("elea-camera-photo", b"true")], "elea-camera-photo"),
            (vec![role, ("elea-camera-photo", b"1")], "elea-camera-photo"),
            (vec![role, ("elea-filename", b"a%2")], "elea-filename"),
            (vec![role, ("elea-filename", b"a%zz.jpg")], "elea-filename"),
            (vec![role, ("elea-filename", b"%C3%28.jpg")], "elea-filename"),
            (vec![role, ("elea-local-id", b"caf\xc3\xa9")], "elea-local-id"),
        ] {
            assert!(rejected(&pairs).contains(header), "{pairs:?}");
        }
    }
}

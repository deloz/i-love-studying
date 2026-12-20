use super::*;

#[test]
fn converts_school_cookies_and_assigns_session_ttl() {
    let now = 1_700_000_000_i64;
    let session = Cookie::build(("we_sid", "secret"))
        .domain(".51vj.cn")
        .path("/")
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .build();
    let Some(persisted) = from_wry_cookie(&session, now) else {
        panic!("expected persisted school cookie");
    };
    assert!(persisted.is_session);
    assert_eq!(persisted.expires_unix, Some(now + SESSION_COOKIE_TTL_SECS));

    let back = to_wry_cookie(&persisted);
    assert_eq!(back.name(), "we_sid");
    assert_eq!(back.value(), "secret");
    // `cookie` 0.18 strips any leading dot from domain per RFC 6265.
    assert_eq!(back.domain(), Some("51vj.cn"));
    assert_eq!(back.http_only(), Some(true));
    assert_eq!(back.secure(), Some(true));

    let foreign = Cookie::build(("x", "y")).domain("example.com").build();
    assert!(from_wry_cookie(&foreign, now).is_none());
}

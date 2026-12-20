use std::time::{SystemTime, UNIX_EPOCH};

use ils_domain::model::CookieSameSite;

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "ils-vault-test-{}-{tag}-{nanos}",
        std::process::id()
    ))
}

fn cookie(name: &str, domain: &str, expires_unix: Option<i64>) -> PersistedCookie {
    PersistedCookie {
        name: name.to_string(),
        value: format!("val-{name}"),
        domain: domain.to_string(),
        path: "/".to_string(),
        expires_unix,
        is_session: expires_unix.is_none(),
        http_only: true,
        secure: true,
        same_site: CookieSameSite::Lax,
    }
}

#[test]
fn saves_only_school_cookies_skips_unchanged_and_clears() {
    let dir = temp_dir("roundtrip");
    let vault_path = dir.join("session_cookies.dat");
    let mut vault = SessionVault::new(vault_path.clone());
    let future = Utc::now().timestamp() + 3600;
    let past = Utc::now().timestamp() - 3600;

    let cookies = vec![
        cookie("sid", "qy.51vj.cn", Some(future)),
        cookie("shared", ".51vj.cn", None),
        cookie("expired", "qy.51vj.cn", Some(past)),
        cookie("foreign", "evil.example", Some(future)),
    ];

    assert_eq!(vault.save_if_changed(&cookies).ok(), Some(true));
    assert_eq!(vault.save_if_changed(&cookies).ok(), Some(false));

    let mut reloaded = SessionVault::new(vault_path.clone());
    let Ok(loaded) = reloaded.load() else {
        panic!("expected vault to load cleanly");
    };
    assert_eq!(loaded.len(), 2);
    assert!(loaded.iter().any(|c| c.name == "sid"));
    assert!(loaded.iter().any(|c| c.name == "shared"));

    assert!(reloaded.clear().is_ok());
    assert!(!vault_path.exists());
    assert_eq!(reloaded.load().ok(), Some(Vec::new()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_corrupted_vault_header() {
    let dir = temp_dir("corrupt");
    let _ = fs::create_dir_all(&dir);
    let vault_path = dir.join("session_cookies.dat");
    let _ = fs::write(&vault_path, b"BAD!!");
    let mut vault = SessionVault::new(vault_path);
    assert!(matches!(
        vault.load(),
        Err(StorageError::InvalidVaultFormat)
    ));
    let _ = fs::remove_dir_all(&dir);
}

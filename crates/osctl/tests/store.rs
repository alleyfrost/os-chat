use osctl::store::SavedConfig;

#[tokio::test]
async fn roundtrip_with_perms_0600() {
    let dir = std::env::temp_dir().join(format!("oschat-store-test-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let c = SavedConfig { network_name:"n".into(), secret:"sec\"re\"t".into(), hostname:"dev-1".into(),
        virtual_ipv4:"10.77.0.2/24".into(), display_name:"MBA".into(), platform:"macos".into(),
        device_token:"t".into(), intro_url:"http://x".into(), bootstrap_peers:vec!["tcp://y".into()],
        current_code: Some("123456".into()) };
    c.save(&dir).await.unwrap();
    let m = std::fs::metadata(dir.join("oschat.toml")).unwrap();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
        // 数据目录不存在 group/other 位（0644 窗口修复：save 收窄至 0700）
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert_eq!(SavedConfig::load(&dir).await.unwrap(), c);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn load_missing_is_clear_error() {
    let err = osctl::store::SavedConfig::load(std::path::Path::new("/nonexistent-oschat-dir-xyz")).await.unwrap_err();
    assert!(format!("{err}").contains("not joined"), "error text: {err}"); // 引导语：`not joined yet — run osctl create or osctl join <code>`
}

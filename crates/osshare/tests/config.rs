use osshare::config::{data_dir, SavedConfig, CONFIG_FILE};
use osshare::error::user_copy;
use osshare_proto::ShareToken;

#[tokio::test]
async fn roundtrip_with_perms_0600() {
    let dir = std::env::temp_dir().join(format!("oschat-cfg-test-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let c = SavedConfig { network_name:"n".into(), secret:"sec\"re\"t".into(), hostname:"dev-1".into(),
        virtual_ipv4:"10.77.0.2/24".into(), display_name:"MBA".into(), platform:"macos".into(),
        device_token:"t".into(), intro_url:"http://x".into(), bootstrap_peers:vec!["tcp://y".into()],
        current_code: Some("123456".into()), revoked: false };
    c.save(&dir).await.unwrap();
    let m = std::fs::metadata(dir.join(CONFIG_FILE)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert_eq!(SavedConfig::load(&dir).await.unwrap(), c);
    std::fs::remove_dir_all(&dir).ok();
}

/// M4d（N2）：被踢/整圈解散后，盘上那份凭证要能被标成「服务端已撤销」，而**不**被删掉。
/// 删掉=把「服务端库被误清、事后从备份还原」这种可恢复事故变成客户端不可恢复的凭证丢失。
#[tokio::test]
async fn mark_revoked_roundtrips_and_keeps_identity() {
    let dir = std::env::temp_dir().join(format!("oschat-cfg-revoked-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let c = SavedConfig { network_name:"n".into(), secret:"sec".into(), hostname:"dev-2".into(),
        virtual_ipv4:"10.77.0.3/24".into(), display_name:"Phone".into(), platform:"android".into(),
        device_token:"t".into(), intro_url:"http://x".into(), bootstrap_peers:vec![],
        current_code: None, revoked: false };
    c.save(&dir).await.unwrap();
    osshare::config::mark_revoked(&dir).await.unwrap();
    let after = SavedConfig::load(&dir).await.unwrap();
    assert!(after.revoked, "标记撤销没落盘");
    // 只多一个位，其余字段原样——token/虚IP/显示名是用户重建圈子时唯一的身份记录。
    assert_eq!(
        SavedConfig { revoked: false, ..after.clone() },
        c,
        "mark_revoked 动了 revoked 以外的字段"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 老文件（还没有 `revoked` 这一键）必须照读，且读出来是 false——否则每次升级到这一版
/// 已入网的设备都会被判成「配置文件损坏」，把一条新加的位变成一次全员重新入网。
#[tokio::test]
async fn config_without_revoked_key_loads_as_not_revoked() {
    let dir = std::env::temp_dir().join(format!("oschat-cfg-legacy-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(CONFIG_FILE),
        "network_name = \"n\"\nsecret = \"sec\"\nhostname = \"dev-1\"\nvirtual_ipv4 = \"10.77.0.2/24\"\ndisplay_name = \"MBA\"\nplatform = \"macos\"\ndevice_token = \"t\"\nintro_url = \"http://x\"\nbootstrap_peers = []\n",
    )
    .unwrap();
    let c = SavedConfig::load(&dir).await.unwrap();
    assert!(!c.revoked, "缺键应折算成 false（这台设备没被撤销过）");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn load_missing_is_clear_error() {
    let err = SavedConfig::load(std::path::Path::new("/nonexistent-oschat-dir-xyz"))
        .await
        .unwrap_err();
    assert!(format!("{err}").contains("not joined"), "error text: {err}");
}

/// 搬运不得改语义：OSCHAT_DATA_DIR 是 app 与 osctl 共用同一份圈子凭证的注入口。
#[tokio::test]
async fn data_dir_honors_env_override() {
    let d = std::env::temp_dir().join(format!("oschat-dir-{}", std::process::id()));
    std::env::set_var("OSCHAT_DATA_DIR", &d);
    assert_eq!(data_dir().unwrap(), d);
    std::env::remove_var("OSCHAT_DATA_DIR");
    // 无注入时回落系统配置目录（不断言具体路径，只断言非空且尾段是 oschat）
    let fallback = data_dir().unwrap();
    assert_eq!(fallback.file_name().unwrap(), "oschat");
}

/// P4 文案表：每个 token 都有人话，且互不相同（spec §9「编译期穷举 + 表长断言」）。
#[test]
fn user_copy_covers_every_token() {
    let all = [
        ShareToken::NoOverlayRoute, ShareToken::WriteTimeout, ShareToken::IdleTimeout,
        ShareToken::Busy, ShareToken::Checksum, ShareToken::ProtoMismatch,
        ShareToken::StorageCorrupt, ShareToken::StorageIo, ShareToken::SendClosed,
        ShareToken::UnknownPeer,
    ];
    let mut seen = std::collections::HashSet::new();
    for t in all {
        let c = user_copy(t);
        assert!(!c.is_empty(), "{t:?} 文案为空");
        assert!(c.chars().any(|ch| ch as u32 > 0x2E80), "{t:?} 文案须中文：{c}");
        assert!(seen.insert(c), "{t:?} 文案与他项重复：{c}");
        assert!(!c.contains(t.as_str()), "{t:?} 文案泄漏 token 字面量：{c}");
    }
    assert_eq!(seen.len(), 10);
}

/// ShareError 的 Display 只出 token；原始 detail 绝不进 Display（P4）。
#[test]
fn share_error_display_is_token_only() {
    let e = osshare::error::ShareError::token(
        ShareToken::Checksum,
        "UPSTREAM-RAW-9f2c: hash mismatch after 40 frames",
    );
    assert_eq!(e.to_string(), "checksum");
    assert!(!e.to_string().contains("UPSTREAM-RAW"));
    assert_eq!(e.token, ShareToken::Checksum);
}

/// osnet 四类 → token 的映射钉死（spec §9：复用 classify_dataplane 已确立的口径）。
#[test]
fn osnet_error_maps_to_share_tokens() {
    use osnet::OsnetError;
    let cases = [
        (OsnetError::Unreachable("no-overlay-route".into()), ShareToken::NoOverlayRoute),
        (OsnetError::Timeout("deadline-exceeded".into()), ShareToken::WriteTimeout),
        (OsnetError::Handshake("x".into()), ShareToken::SendClosed),
        (OsnetError::Config("y".into()), ShareToken::StorageIo),
    ];
    for (src, want) in cases {
        assert_eq!(osshare::error::ShareError::osnet(&src).token, want, "{src:?}");
    }
}

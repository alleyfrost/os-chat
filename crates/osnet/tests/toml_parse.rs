use osnet::{OsnetConfig};

fn cfg() -> OsnetConfig {
    OsnetConfig {
        network_name: "oschat-ab12cd34".into(),
        network_secret: "s3cr3't\"quote".into(),
        hostname: "dev-1".into(),
        display_name: "MBA".into(), // roster 侧显示名，不进 TOML
        instance_name: "dev-1-4242".into(),
        virtual_ipv4: "10.77.0.2/24".into(),
        peer_uris: vec!["tcp://127.0.0.1:11010".into()],
        physical_listener: None,
        intro_url: "http://127.0.0.1:17540".into(),
        device_token: "tok".into(),
    }
}

#[test]
fn toml_contains_no_tun_and_identity() {
    let t = cfg().to_toml();
    assert!(t.contains("no_tun = true"));
    assert!(t.contains("hostname = \"dev-1\""));
    assert!(t.contains("ipv4 = \"10.77.0.2/24\""));
    assert!(t.contains("tcp://127.0.0.1:11010"));
    assert!(!t.contains("display_name")); // easytier TomlConfig 无此 key，误入即解析失败
}

#[test]
fn toml_escapes_quotes_in_secret() {
    let t = cfg().to_toml(); // secret 含单双引号
    // 用真实 loader 解析即最强断言：解析失败 panic
    easytier_core::config::toml::TomlConfigLoader::new_from_str(&t).unwrap();
}

#[test]
fn physical_listener_present_when_set() {
    let mut c = cfg();
    c.physical_listener = Some("tcp://0.0.0.0:21001".into());
    let t = c.to_toml();
    assert!(t.contains("listeners = [\"tcp://0.0.0.0:21001\"]"));
    easytier_core::config::toml::TomlConfigLoader::new_from_str(&t).unwrap();
}

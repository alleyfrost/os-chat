/// osnet 实例配置：字段即 Task 4+ 控制面所需的最小信息集
/// （intro_url/device_token 不进 TOML，供控制引擎兑换/上报用）。
#[derive(Clone, Debug)]
pub struct OsnetConfig {
    pub network_name: String,
    pub network_secret: String,
    pub hostname: String,
    /// 控制面/roster 侧显示名。不进 easytier TOML（上游无此 key），
    /// 由 Task 4 `LocalInfo` 消费（Hello.display_name）。
    pub display_name: String,
    pub instance_name: String,
    pub virtual_ipv4: String,
    pub peer_uris: Vec<String>,
    pub physical_listener: Option<String>,
    pub intro_url: String,
    pub device_token: String,
}

fn q(s: &str) -> String {
    format!("{:?}", s)
}

impl OsnetConfig {
    /// 生成 easytier TomlConfig 可解析的配置文本。
    /// 引号安全由 toml_parse 测试用真实 loader 解析证明；no_tun 必填（M0：非 root macOS 缺则起不来）。
    pub fn to_toml(&self) -> String {
        let listeners = self
            .physical_listener
            .as_ref()
            .map(|l| format!("listeners = [{}]\n", q(l)))
            .unwrap_or_default();
        let peers = if self.peer_uris.is_empty() {
            String::new()
        } else {
            let items: Vec<String> = self
                .peer_uris
                .iter()
                .map(|u| format!("{{ uri = {} }}", q(u)))
                .collect();
            format!("peer = [{}]\n", items.join(", "))
        };
        format!(
            "hostname = {}\ninstance_name = {}\nipv4 = {}\n{}{}\n[flags]\nno_tun = true\n\n[network_identity]\nnetwork_name = {}\nnetwork_secret = {}\n",
            q(&self.hostname),
            q(&self.instance_name),
            q(&self.virtual_ipv4),
            listeners,
            peers,
            q(&self.network_name),
            q(&self.network_secret)
        )
    }
}

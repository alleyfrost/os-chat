//! 出界形态：IPC 上流动的**只有**这几个结构体的 JSON，Rust 内部类型一律不过界。
//!
//! 命名纪律：serde `camelCase`（JS 侧习惯），错误两项固定 `errorToken`（kebab，来自
//! `ShareToken::as_str()`）+ `errorCopy`（来自 `osshare::error::user_copy`）。
//! 裁决 3：前端**不建第二张文案表**——文案单源在 Rust，前端只渲染收到的 `errorCopy`。
//! 时间戳一律 epoch 毫秒整数过界，本地时区由前端渲染（spec §6）。

use osnet::PeerState;
use osshare::config::SavedConfig;
use osshare::error::user_copy;
use osshare::outbox::StateEvent;
use osshare::store::{InboxRow, OutRow};
use osshare_proto::{KnownShareItem, ShareItem, ShareToken};
use serde::Serialize;

/// `circle_status` / `create_circle` / `join_circle` 的返回体（spec §6）。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CircleDto {
    /// 本机有可用的 oschat.toml（不等于已连上）。
    pub joined: bool,
    /// 组网 + 分享面就绪（Hub 存在）。
    pub ready: bool,
    pub network_name: String,
    pub display_name: String,
    pub hostname: String,
    pub virtual_ipv4: String,
    pub platform: String,
    /// 匹配码：给用户看、拿去另一台设备入网的字符串。不是凭证。
    pub current_code: Option<String>,
    /// 裁决 C：`store:recovered` 的兜底读法。
    pub recovered: bool,
    /// 最近一次装配失败的人话（None = 没有）。
    pub error_copy: Option<String>,
    /// F-4（spec §9）：LAN 面 bind 失败的降级人话——表驱动文案（LAN_NOT_READY 一句），
    /// **绝不是**上游原文。None = 局域网面正常。随 `circle_status`/`circle:changed` 出界。
    pub lan_error: Option<String>,
    /// M3c（spec §5.1）：另存出口的形态。`"media"` = 手机存系统位置（`save_to_media`）；
    /// `"dialog"` = 桌面走保存面板（`save_to`）；`None` = 两个都不给（未知平台）。
    /// 前端不建第二张平台表——`saveMode` 的值就是按钮的形状（见 state.js / Conversation.vue）。
    pub save_mode: Option<String>,
}

/// 左栏设备行。`last_error` 故意没有（裁决 D）。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PeerDto {
    pub hostname: String,
    pub display_name: String,
    pub online: bool,
    pub rtt_ms: Option<u64>,
    /// 设备唯一码（跨平面合并键）；None = 对端未上报（旧版本/未入圈）。
    pub device_uid: Option<String>,
    /// 该会话未读条数（spec §7 左栏角标）。0 也照样出界——前端不需要 `??`。
    pub unread: i64,
}

/// `unread` 来自 `Store::inbox_unread_counts()`（`Vec<(from_hostname, n)>`）。
/// 传 `&[]` 是合法的：命令侧在库里查不到计数（例如刚装配好的首帧）就全 0。
/// 两个入参都是纯数据，因此这条函数可单测；**泵与 `peers` 命令共用它**，角标口径只有一处定义。
pub fn peers_dto(rows: &[PeerState], unread: &[(String, i64)]) -> Vec<PeerDto> {
    let mut v: Vec<PeerDto> = rows
        .iter()
        .map(|p| PeerDto {
            hostname: p.hostname.clone(),
            display_name: p.display_name.clone(),
            online: p.app_online,
            rtt_ms: p.rtt_ms,
            device_uid: p.device_uid.clone(),
            unread: unread
                .iter()
                .find(|(h, _)| h == &p.hostname)
                .map(|(_, n)| *n)
                .unwrap_or(0),
        })
        .collect();
    // 左栏顺序稳定：在线优先，再按 hostname 升序。前端不再自己排序，避免两次渲染打架。
    // 排序键不含任何时间依赖，因此可单测（Step 1 三条排序断言就是它的门）。
    v.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.hostname.cmp(&b.hostname)));
    v
}

pub fn circle_dto(
    cfg: Option<&SavedConfig>,
    joined: bool,
    ready: bool,
    recovered: bool,
    error_copy: Option<String>,
    lan_error: Option<String>,
) -> CircleDto {
    // 未入网返回空串而不是 null：前端不需要对五个身份字段各写一次 null 检查。
    let (network_name, display_name, hostname, virtual_ipv4, current_code) = match cfg {
        Some(c) => (
            c.network_name.clone(),
            c.display_name.clone(),
            c.hostname.clone(),
            c.virtual_ipv4.clone(),
            c.current_code.clone(),
        ),
        None => (
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            None,
        ),
    };
    CircleDto {
        joined,
        ready,
        network_name,
        display_name,
        hostname,
        virtual_ipv4,
        // 平台串取编译目标，**不**取 `SavedConfig.platform`：未入网的设备上还没有配置文件，
        // 而窗口此刻就需要底色（Task 7 的 `[data-platform=…]` CSS 分支）。配置文件里那一份
        // 是给 intro-svc 的名单看的（安卓设备也往里写），两者用途不同，别合。
        platform: std::env::consts::OS.to_string(),
        current_code,
        recovered,
        error_copy,
        lan_error,
        save_mode: save_mode_for(std::env::consts::OS).map(str::to_string),
    }
}

/// 平台串 → 另存出口形态（表驱动纯函数，与 `platform` 字段同源取编译目标，不取 SavedConfig：
/// 未入网的第一屏也需要入口形状正确）。成品句不在这张表里——`media` 的文案在
/// `platform::save_media_copy`，`dialog` 的失败句在 `commands` 的常量表，两处各自单源。
fn save_mode_for(platform: &str) -> Option<&'static str> {
    match platform {
        "android" => Some("media"),
        "macos" | "windows" | "linux" => Some("dialog"),
        _ => None,
    }
}

/// 收件条目（`inbox_list` 的一项与 `inbox:new` 的载荷**同一个类型**，这是 Task 5 一条专测的对象）。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InboxDto {
    pub id: String,
    /// 库里 `inbox.kind` 列：`text` | `file` | `unknown`。单源，不从 meta 反推。
    pub kind: String,
    pub from_hostname: String,
    pub from_display: String,
    pub size: i64,
    /// epoch 毫秒；本地时区由前端渲染（spec §6）。
    pub received_at: i64,
    pub read: bool,
    pub text: Option<String>,
    pub file_name: Option<String>,
    /// `blob_path.is_some()`。**路径本身不过界**（spec §5.1 的 `blobs/<id>/<name>` 是实现细节，
    /// 出界等于给前端一条拼本机路径的能力）。前端只用它决定「另存到…」是否可点。
    pub has_blob: bool,
    /// 未知 kind 或 meta 解析失败时的原文（spec §7「不隐藏不报错」）。已知 kind 恒为 None。
    pub raw: Option<String>,
    /// 文件名后缀是 WebView 能直接解码的图片 → 会话里就地预览（`inbox_image`）。
    /// **不是**「已保存到磁盘」的意思：预览从应用缓存读，另存仍要用户点那一下。
    pub is_image: bool,
}

/// WebView 能直接画的位图后缀。**故意不含 svg**：`data:image/svg+xml` 在部分内核上仍会执行
/// 内联脚本，而图片来自对端，等于把对端的脚本放进本机 WebView；也不含 heic——桌面 WebView 多数解不了。
pub fn is_image_name(name: &str) -> bool {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif")
}

/// `inbox.kind` 与 meta 的解析结果可能不一致（库里写 `text`、meta 是坏 JSON），
/// 这时**两边都不许骗人**：`text` 留 None，`raw` 给出原文。前端见 `raw` 即显示摘要 + 升级提示。
pub fn entry(r: &InboxRow) -> InboxDto {
    let item = serde_json::from_str::<ShareItem>(&r.meta_json).ok();
    let (text, file_name) = match &item {
        Some(ShareItem::Known(KnownShareItem::Text { body })) => (Some(body.clone()), None),
        Some(ShareItem::Known(KnownShareItem::File { name, .. })) => (None, Some(name.clone())),
        // ShareItem::Unknown 与解析失败都走这里：kind 已经是 "unknown"（服务端写的），raw 兜住显示。
        Some(ShareItem::Unknown(_)) | None => (None, None),
    };
    let raw = match &item {
        Some(ShareItem::Unknown(_)) | None => Some(r.meta_json.clone()),
        Some(ShareItem::Known(_)) => None,
    };
    InboxDto {
        id: r.id.clone(),
        kind: r.kind.clone(),
        from_hostname: r.from_hostname.clone(),
        from_display: r.from_display.clone(),
        size: r.size,
        received_at: r.received_at,
        read: r.read,
        // 先算再 move：`file_name` 后面要移进 DTO。
        // 只对真文件判：文本没有名字；meta 坏掉时 file_name 为 None，也就没有预览可谈。
        is_image: file_name.as_deref().is_some_and(is_image_name),
        text,
        file_name,
        has_blob: r.blob_path.is_some(),
        raw,
    }
}

/// `outbox:state` 的载荷。**只带进度，不带 total_size**：字节总数住在 `OutDto`（`outbox_list`）里，
/// 前端按 id 把两者合成一张卡片（Task 6）。这个分工不是偷懒——spec §6 明写 progress 只存在于内存态，
/// 重启后行回 `queued` 而百分比归零，若把 total 塞进事件，重启后的一瞬间就会出现「有百分比、无排队态」。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OutEventDto {
    pub id: String,
    pub target: String,
    /// `OutState::as_str()`：`queued` | `sending` | `delivered` | `failed`。
    pub state: String,
    pub error_token: Option<String>,
    pub error_copy: Option<String>,
    pub attempts: i64,
    /// 已交字节（内存态进度）。None = 当前没有进度可报（queued / 刚重启）。
    pub sent: Option<u64>,
    /// 送达时刻（毫秒 epoch）。**只有 delivered 事件非 None**，与 `store.outbox_set_state` 写的
    /// 是同一个 ts（`outbox.rs::finish()`）。前端 `applyOutEvent` 只在非 None 时合并到 `row.sentAt`，
    /// 让 `Conversation.vue` 的 `stampOf` 立刻能从「待发送」翻到真实时间——F-2 的修法。
    pub sent_at: Option<i64>,
}

pub fn out_event(e: &StateEvent) -> OutEventDto {
    OutEventDto {
        id: e.id.clone(),
        target: e.target.clone(),
        state: e.state.as_str().to_string(),
        error_token: e.error_token.as_ref().map(|t| t.as_str().to_string()),
        // 裁决 3：token 与文案成对出界，文案由 Rust 单源生成。
        error_copy: e.error_token.map(|t| user_copy(t).to_string()),
        attempts: e.attempts,
        sent: e.sent,
        sent_at: e.sent_at,
    }
}

/// 发送卡片的一行（`outbox_list` 的一项与 `send_text`/`send_file` 的返回体同一个类型）。
/// 与 `OutEventDto` 的分工：这里是**行**（有 total、有文件名、有 sentAt），那里是**进度**（只有 sent）。
/// 前端按 id+target 合并（Task 6），所以两边都带这两个键。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OutDto {
    pub id: String,
    /// 库里 `target_hostname`。`peers_dto` 的 hostname 与它是同一个字符串，合并键因此可靠。
    pub target: String,
    /// 库里 `kind` 列：`text` | `file`。
    pub kind: String,
    /// 自己发出去的那条文本正文。没有它，右栏的会话流画不出自己的气泡
    /// （收件有 `InboxDto.text`，发件必须同形，否则「会话流」只剩对方半边）。
    pub text: Option<String>,
    pub file_name: Option<String>,
    pub total_size: i64,
    /// `queued` | `sending` | `delivered` | `failed`（库里就是这四个 kebab 串，原样过界）。
    pub state: String,
    pub error_token: Option<String>,
    pub error_copy: Option<String>,
    pub attempts: i64,
    pub sent_at: Option<i64>,
    /// 与 `InboxDto.raw` 同规则：未知 kind / meta 坏掉时给原文，前端显示「请升级发送端」再兜一层。
    pub raw: Option<String>,
}

pub fn out_row_dto(r: &OutRow) -> OutDto {
    // 文件名与正文都从 meta 里取，规则与 `entry()` 逐字对齐（同源同形，前端一套渲染）。
    let item = serde_json::from_str::<ShareItem>(&r.meta_json).ok();
    let (text, file_name) = match &item {
        Some(ShareItem::Known(KnownShareItem::Text { body })) => (Some(body.clone()), None),
        Some(ShareItem::Known(KnownShareItem::File { name, .. })) => (None, Some(name.clone())),
        Some(ShareItem::Unknown(_)) | None => (None, None),
    };
    let raw = match &item {
        Some(ShareItem::Unknown(_)) | None => Some(r.meta_json.clone()),
        Some(ShareItem::Known(_)) => None,
    };
    // 库里读回的 token 必须过 `ShareToken::parse`：认不出来就当没有（裁决 3：前端没有第二张表）。
    // 原文进 tracing——它要么是表里的串，要么是旧版本写的串，两者都值得进日志，都不值得进 UI。
    let token = r.error_token.as_deref().and_then(ShareToken::parse);
    if r.error_token.is_some() && token.is_none() {
        tracing::warn!("outbox 行 {} 的 error_token 不在词表里: {:?}", r.id, r.error_token);
    }
    OutDto {
        id: r.id.clone(),
        target: r.target_hostname.clone(),
        kind: r.kind.clone(),
        text,
        file_name,
        total_size: r.total_size,
        state: r.state.clone(),
        error_token: token.map(|t| t.as_str().to_string()),
        // `user_copy` 回 `&'static str`（osshare 单源），过界要 owned，故 to_string（同 `out_event`）。
        error_copy: token.map(|t| user_copy(t).to_string()),
        attempts: r.attempts,
        sent_at: r.sent_at,
        raw,
        // 注意：blob_path（发送源的用户本机全路径）与 sha256、next_retry_at 一律不过界。
    }
}

// —— M5：局域网面（径向 UI 的外圈设备 + 两张弹窗的载荷）

/// 外圈一台局域网设备。`ip` 出界（前端不显示但要可查——e2e 取证的抓手）；
/// `tcp`（对端直连口）**不过界**：那是协议实现细节，前端从来不需要自己拨号。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LanPeerDto {
    pub hostname: String,
    pub display_name: String,
    pub ip: String,
    pub online: bool,
    pub friend: bool,
    /// 该来源的未读收件数。**一处口径（spec §7 + F-2）**：快照命令（lan_scan/lan_peers/
    /// lan_interconnect）与泵的 Device 事件都现读同一 store 的 `inbox_unread_counts`——
    /// 事件帧绝不带空表合成的假 0（那会把真相快照刚挂上的角标清零）。
    pub unread: i64,
    /// M5d：这台局域网设备在**圈子面**的主机名（`dev-N`），由它自己发的 ping/pong 带来。
    /// `null` = 对面未入圈或版本旧 → 前端**不并**，退回两个节点（并错比不并贵）。
    pub circle_host: Option<String>,
    /// 设备唯一码（跨平面合并主键）；None = 对面未上报。
    pub device_uid: Option<String>,
}

/// 映射口径与 `peers_dto` 同源：unread 按 hostname 挂、挂不到就是 0。
pub fn lan_peer_dto(d: &crate::lan::discovery::Device, unread: &[(String, i64)]) -> LanPeerDto {
    LanPeerDto {
        hostname: d.hostname.clone(),
        display_name: d.display_name.clone(),
        ip: d.ip.clone(),
        online: d.online,
        friend: d.friend,
        circle_host: d.circle_host.clone(),
        device_uid: d.device_uid.clone(),
        unread: unread
            .iter()
            .find(|(h, _)| h == &d.hostname)
            .map(|(_, n)| *n)
            .unwrap_or(0),
    }
}

/// `lan:pending` 弹窗载荷：来源 + 一条消息的元数据（字节体住在服务端 tmp，过了确认门才落收件箱）。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PendingDto {
    pub id: String,
    pub host: String,
    pub disp: String,
    /// `text` | `file`。
    pub kind: String,
    pub name: Option<String>,
    pub size: i64,
}

pub fn pending_dto(p: &crate::lan::PendingMeta) -> PendingDto {
    PendingDto {
        id: p.id.clone(),
        host: p.host.clone(),
        disp: p.disp.clone(),
        kind: p.kind.clone(),
        name: p.name.clone(),
        size: p.size,
    }
}

/// `lan:invite` 弹窗载荷。**code（6 位匹配码）唯一一次跨 IPC**：只进这一条弹窗文案，
/// 不落日志、不进存储、不拼进任何 URL（spec §5.4 / 用户级 standing rule）。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InviteDto {
    pub host: String,
    pub disp: String,
    pub network_name: String,
    pub code: String,
}

pub fn invite_dto(i: &crate::lan::InviteMeta) -> InviteDto {
    InviteDto {
        host: i.host.clone(),
        disp: i.disp.clone(),
        network_name: i.network_name.clone(),
        code: i.code.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osnet::PeerState;
    use osshare::config::SavedConfig;
    use osshare::outbox::StateEvent;
    use osshare::store::{InboxRow, OutState};
    use osshare_proto::ShareToken;

    fn peer(h: &str, d: &str, online: bool, rtt: Option<u64>, err: Option<&str>) -> PeerState {
        PeerState {
            hostname: h.into(),
            display_name: d.into(),
            app_online: online,
            rtt_ms: rtt,
            last_error: err.map(str::to_string),
            device_uid: None,
        }
    }

    /// 裁决 D 的钉：last_error 是上游原文，绝不出界。
    /// 输入顺序故意「离线在前」——排序断言才有意义。
    #[test]
    fn peers_dto_maps_state_sorts_online_first_and_never_carries_last_error() {
        let v = peers_dto(
            &[
                peer("dev-2", "Studio", false, None, Some("DataPlaneError { kind: NoOverlayRoute }")),
                peer("dev-1", "MBA", true, Some(4), None),
            ],
            &[],
        );
        let j = serde_json::to_string(&v).unwrap();
        assert!(j.contains("\"hostname\":\"dev-1\""), "{j}");
        assert!(j.contains("\"rttMs\":4"), "{j}");
        assert!(j.contains("\"online\":true") && j.contains("\"online\":false"), "{j}");
        assert!(!j.contains("DataPlaneError"), "{j}");
        assert!(!j.contains("NoOverlayRoute"), "{j}");
        assert!(!j.contains("lastError"), "{j}");
        // 离线项不许被丢掉：左栏要能列出「灰点」设备
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].hostname, "dev-1", "在线项排在前面");
        assert_eq!(v[1].hostname, "dev-2");
        assert_eq!(v[1].rtt_ms, None);
        assert_eq!(v[1].unread, 0, "没有计数时是 0，不是 null");
    }

    /// 同为在线时按 hostname 升序：排序键必须完全确定，否则同一份数据两次渲染会换位置。
    #[test]
    fn peers_dto_is_fully_deterministic() {
        let v = peers_dto(
            &[
                peer("dev-3", "C", true, None, None),
                peer("dev-1", "A", true, None, None),
                peer("dev-2", "B", true, None, None),
            ],
            &[],
        );
        assert_eq!(
            v.iter().map(|p| p.hostname.as_str()).collect::<Vec<_>>(),
            vec!["dev-1", "dev-2", "dev-3"]
        );
    }

    /// 未读计数按 hostname 挂到对应行上：库里返回的顺序与 peers() 不一致也必须挂对。
    /// 排序**不**按未读排（左栏顺序变了用户会以为设备掉线过）。
    #[test]
    fn peers_dto_attaches_unread_by_hostname() {
        let v = peers_dto(
            &[
                peer("dev-1", "MBA", true, None, None),
                peer("dev-2", "Studio", true, None, None),
            ],
            &[("dev-2".into(), 3), ("ghost".into(), 9)],
        );
        assert_eq!(v[0].unread, 0, "dev-1 无计数");
        assert_eq!(v[1].unread, 3, "dev-2 计数挂在正确的行上");
        assert_eq!(v.len(), 2, "名单里没有的 hostname（ghost）不得凭空多出一行");
    }

    /// F-4（spec §9）：CircleDto 必须携带 `lan_error`——局域网面 bind 降级的表驱动人话。
    /// None 出 null（前端 `??` 免检），Some 出逐字文案；这两态就是「局域网不可用」唯一的出界通道。
    #[test]
    fn circle_dto_carries_lan_error_as_table_copy_or_null() {
        let d = circle_dto(None, false, true, false, None, None);
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"lanError\":null"), "{j}");
        let d = circle_dto(
            None,
            false,
            true,
            false,
            None,
            Some(crate::lan::LAN_NOT_READY.to_string()),
        );
        assert_eq!(d.lan_error.as_deref(), Some(crate::lan::LAN_NOT_READY));
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"lanError\":\"局域网服务没能起来"), "{j}");
        // 红线复核：降级人话里没有上游原文的位置（bind 错误串绝不从这条字段出界）
        assert!(!j.contains("PermissionDenied") && !j.contains("Address"), "{j}");
    }

    /// 裁决 3 + 泄露钉测的雏形：CircleDto 里没有 secret / device_token / intro_url / bootstrap_peers。
    #[test]
    fn circle_dto_drops_every_credential() {
        let cfg = SavedConfig {
            network_name: "oschat-abcd1234".into(),
            secret: "SUPERSECRETFORMEONLY".into(),
            hostname: "dev-1".into(),
            virtual_ipv4: "10.77.0.2".into(),
            display_name: "MBA".into(),
            platform: "macos".into(),
            device_token: "DEVTOKENFORMEONLY".into(),
            intro_url: "https://intro.example".into(),
            bootstrap_peers: vec!["tcp://127.0.0.1:11010".into()],
            current_code: Some("123456".into()),
            revoked: false,
        };
        let d = circle_dto(Some(&cfg), true, true, false, None, None);
        let j = serde_json::to_string(&d).unwrap();
        for leak in ["SUPERSECRETFORMEONLY", "DEVTOKENFORMEONLY", "intro.example", "11010", "bootstrapPeers"] {
            assert!(!j.contains(leak), "{leak} 泄进 circle_status: {j}");
        }
        assert!(j.contains("\"networkName\":\"oschat-abcd1234\""), "{j}");
        assert!(j.contains("\"virtualIpv4\":\"10.77.0.2\""), "{j}");
        // 匹配码是给用户看的（他要拿这串去另一台设备加入），不是凭证。
        assert!(j.contains("\"currentCode\":\"123456\""), "{j}");
        assert!(j.contains("\"ready\":true") && j.contains("\"joined\":true"), "{j}");
        assert!(j.contains("\"errorCopy\":null"), "{j}");
    }

    /// 未入网态：三个身份字段是空串而不是 null——前端因此不需要对它们做 null 检查。
    /// `platform` 在这条路径上必须非空：它来自编译目标而不是配置文件，Task 7 的
    /// `[data-platform=…]` CSS 分支从未入网的第一屏就需要它选底色。
    #[test]
    fn circle_dto_without_config_is_empty_not_null() {
        let d = circle_dto(None, false, false, false, None, None);
        assert!(!d.joined && !d.ready);
        assert_eq!(d.network_name, "");
        assert_eq!(d.current_code, None);
        assert_eq!(d.platform, std::env::consts::OS);
        assert!(!d.platform.is_empty(), "未入网时 platform 不能是空串——CSS 分支会退化");
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"displayName\":\"\""), "{j}");
        assert!(j.contains(&format!("\"platform\":\"{}\"", std::env::consts::OS)), "{j}");
    }

    /// M3c（spec §5.1）：另存入口从「屏蔽与否」的两个态变成三个态——
    /// media（手机走系统存储）/ dialog（桌面走保存面板）/ None（既不存也不给面板）。
    /// 第一条钉表本身，第二条钉 camelCase 出界形状。
    #[test]
    fn save_mode_table_is_platform_driven() {
        assert_eq!(save_mode_for("android"), Some("media"));
        for p in ["macos", "windows", "linux"] {
            assert_eq!(save_mode_for(p), Some("dialog"), "{p} 该给保存面板");
        }
        for p in ["freebsd", "unknown", ""] {
            assert_eq!(save_mode_for(p), None, "{p} 两种出口都不该给");
        }
    }

    #[test]
    fn circle_dto_carries_save_mode_and_drops_the_legacy_field() {
        let d = circle_dto(None, false, true, false, None, None);
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"saveMode\":"), "{j}");
        assert!(!j.contains("saveBlocked"), "{j}：旧字段必须下线，不能两个都在");
    }

    fn row(kind: &str, meta: &str, blob: Option<&str>) -> InboxRow {
        InboxRow {
            id: "b0".into(),
            kind: kind.into(),
            from_hostname: "dev-2".into(),
            from_display: "Studio".into(),
            meta_json: meta.into(),
            blob_path: blob.map(str::to_string),
            size: 4096,
            received_at: 1_715_758_447_950,
            read: false,
            deleted: false,
        }
    }

    /// 文本条目：`body` 从 meta_json 里取出来放在 `text`，`kind` 以库里列为准（不落第二事实源）。
    /// `raw` 必须是 None——已知 kind 不需要原文摘要，前端才不会被诱导出「两条都渲染」。
    #[test]
    fn entry_expands_text_meta() {
        let e = entry(&row("text", r#"{"kind":"text","body":"hi"}"#, None));
        assert_eq!(e.kind, "text");
        assert_eq!(e.text.as_deref(), Some("hi"));
        assert_eq!(e.file_name, None);
        assert_eq!(e.raw, None);
        assert!(!e.has_blob, "文本条目没有 blob");
        assert_eq!(e.received_at, 1_715_758_447_950);
        let j = serde_json::to_string(&e).unwrap();
        assert!(j.contains("\"fromDisplay\":\"Studio\""), "{j}");
        assert!(!j.contains("deleted"), "{j}");
    }

    /// 文件条目：给名字与 has_blob（「另存到…」按钮的唯一启用条件），不给 blob 路径。
    /// `blobPath` 一旦出界，前端就有能力拼出一条本机文件路径——那是 IPC 契约之外的口子。
    #[test]
    fn entry_expands_file_meta_without_the_blob_path() {
        let e = entry(&row(
            "file",
            r#"{"kind":"file","name":"report.pdf","size":4096,"sha256":"aa"}"#,
            Some("blobs/b0/report.pdf"),
        ));
        assert_eq!(e.kind, "file");
        assert_eq!(e.file_name.as_deref(), Some("report.pdf"));
        assert_eq!(e.text, None);
        assert!(e.has_blob);
        assert_eq!(e.raw, None);
        let j = serde_json::to_string(&e).unwrap();
        assert!(j.contains("\"fileName\":\"report.pdf\""), "{j}");
        assert!(j.contains("\"hasBlob\":true"), "{j}");
        for leak in ["blobs/b0", "blobPath", "sha256"] {
            assert!(!j.contains(leak), "{leak} 泄进 inbox DTO: {j}");
        }
    }

    #[test]
    fn image_extensions_are_previewable_but_svg_is_not() {
        for ok in ["a.png", "B.JPG", "x.jpeg", "y.gif", "z.webp", "m.bmp", "n.avif"] {
            assert!(is_image_name(ok), "{ok} 应该能预览");
        }
        for no in ["a.svg", "a.heic", "a.pdf", "noext", "a.png.txt", ""] {
            assert!(!is_image_name(no), "{no} 不该走图片预览");
        }
        let e = entry(&row(
            "file",
            r#"{"kind":"file","name":"photo.JPG","size":10,"sha256":"aa"}"#,
            Some("blobs/b0/photo.JPG"),
        ));
        assert!(e.is_image);
        let f = entry(&row(
            "file",
            r#"{"kind":"file","name":"doc.pdf","size":10,"sha256":"aa"}"#,
            Some("blobs/b0/doc.pdf"),
        ));
        assert!(!f.is_image);
    }

    /// 未知 kind（spec §7「不隐藏不报错」）：kind 用库里的 "unknown"，原文进 `raw` 供摘要显示。
    /// meta_json 解析不出 ShareItem 也走同一条路径——坏 meta 不该让整条记录消失。
    #[test]
    fn entry_keeps_unknown_kind_as_raw_text() {
        let e = entry(&row("unknown", r#"{"kind":"handoff","device":"tv"}"#, None));
        assert_eq!(e.kind, "unknown");
        assert_eq!(e.text, None);
        assert!(e.raw.as_deref().unwrap().contains("handoff"));
        // 解析失败的同一条路径：库里 kind=text 但 meta 是坏 JSON
        let bad = entry(&row("text", "{ not json", None));
        assert_eq!(bad.kind, "text");
        assert_eq!(bad.text, None, "解析失败不得凭空造出一个空正文");
        assert!(bad.raw.is_some(), "坏 meta 必须仍然可见");
    }

    /// 进度事件形态：state 用 `OutState::as_str()`（kebab），错误两项按裁决 3 成对出现。
    /// `sent` 是已交字节，载荷里**没有** total——前端把这条合进 `outbox_list` 的行（Task 6/8），
    /// 因为 total_size 在行里，重启后行回 queued 而进度归零，两半各有一个事实源。
    #[test]
    fn out_event_carries_token_and_copy_together() {
        let e = out_event(&StateEvent {
            id: "b0".into(),
            target: "dev-2".into(),
            state: OutState::Failed,
            error_token: Some(ShareToken::NoOverlayRoute),
            attempts: 3,
            sent: None,
            sent_at: None,
        });
        assert_eq!(e.state, "failed");
        assert_eq!(e.error_token.as_deref(), Some("no-overlay-route"));
        assert_eq!(e.error_copy.as_deref(), Some(user_copy(ShareToken::NoOverlayRoute)));
        assert_eq!(e.attempts, 3);
        assert_eq!(e.sent, None);
        assert_eq!(e.sent_at, None, "failed 事件不带送达时刻");
        let j = serde_json::to_string(&e).unwrap();
        assert!(j.contains("\"errorToken\":\"no-overlay-route\""), "{j}");
        assert!(j.contains("对方设备当前不可达"), "{j}");

        // 有 token 必有 copy；无 token 必两者皆空——前端可以只看 errorCopy。
        let q = out_event(&StateEvent {
            id: "b0".into(),
            target: "all".into(),
            state: OutState::Sending,
            error_token: None,
            attempts: 0,
            sent: Some(262_144),
            sent_at: None,
        });
        assert_eq!(q.state, "sending");
        assert_eq!(q.error_copy, None);
        assert_eq!(q.sent, Some(262_144));
        assert_eq!(q.sent_at, None, "sending 事件不带送达时刻");
    }

    /// F-2 门：**只有 delivered 事件带 sentAt**。前端 applyOutEvent 靠这条把
    /// `Conversation.vue` 的 stamp 从「待发送」翻到真实时间，不用等下一次 `pull()`。
    /// queued/sending/failed 三条都写 None——「送达时刻还没到」不是「送达时刻丢了」。
    #[test]
    fn out_event_carries_sent_at_only_on_delivered() {
        let ts: i64 = 1_791_771_525_000;
        let d = out_event(&StateEvent {
            id: "b0".into(),
            target: "dev-2".into(),
            state: OutState::Delivered,
            error_token: None,
            attempts: 1,
            sent: Some(4096),
            sent_at: Some(ts),
        });
        assert_eq!(d.state, "delivered");
        assert_eq!(d.sent_at, Some(ts));
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains(&format!("\"sentAt\":{ts}")), "{j}");
    }

    fn out_row(target: &str, state: &str, token: Option<&str>, sent_at: Option<i64>) -> OutRow {
        OutRow {
            id: "b0".into(),
            target_hostname: target.into(),
            kind: "file".into(),
            meta_json: r#"{"kind":"file","name":"report.pdf","size":4096,"sha256":"aa"}"#.into(),
            blob_path: Some("/Users/me/Downloads/report.pdf".into()),
            total_size: 4096,
            state: state.into(),
            error_token: token.map(str::to_string),
            attempts: 2,
            next_retry_at: 0,
            sent_at,
        }
    }

    /// 卡片三态的人话半区：`errorToken` 认得出来才配 `errorCopy`（表驱动，spec §9）。
    /// **发送源路径绝不出界**：`blob_path` 列里存的是用户选的本机文件全路径。
    #[test]
    fn out_row_dto_maps_state_and_token_without_the_source_path() {
        let d = out_row_dto(&out_row("dev-2", "failed", Some("no-overlay-route"), None));
        assert_eq!(d.state, "failed");
        assert_eq!(d.error_token.as_deref(), Some("no-overlay-route"));
        assert_eq!(d.error_copy.as_deref(), Some(user_copy(ShareToken::NoOverlayRoute)));
        assert_eq!(d.file_name.as_deref(), Some("report.pdf"), "卡片标题要有文件名");
        assert_eq!(d.text, None, "文件行没有正文");
        assert_eq!(d.raw, None, "已知 kind 恒不露 raw（前端据此决定要不要画「请升级」）");
        assert_eq!(d.total_size, 4096, "进度条的分母只有行里有");
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"target\":\"dev-2\""), "{j}");
        for leak in ["Users/me", "blobPath", "Downloads", "sha256", "nextRetryAt"] {
            assert!(!j.contains(leak), "{leak} 泄进 outbox DTO: {j}");
        }
    }

    /// 自己发出去的文本要能在会话流里画出自己的气泡：`text` 与 `InboxDto.text` 同形同规则。
    #[test]
    fn out_row_dto_carries_the_text_body() {
        let mut r = out_row("dev-2", "delivered", None, Some(1_715_758_447_950));
        r.kind = "text".into();
        r.meta_json = r#"{"kind":"text","body":"晚上八点"}"#.into();
        r.total_size = 12;
        let d = out_row_dto(&r);
        assert_eq!(d.text.as_deref(), Some("晚上八点"));
        assert_eq!(d.file_name, None);
        assert_eq!(d.raw, None);
        assert_eq!(d.kind, "text");
    }

    /// 库里写着表里没有的 token 串（旧版本行 / 手工改库）：**两半都不出界**，原文只进日志。
    /// 宁可是「失败但没有解释」，也不给前端一个它渲染不了的字符串——前端没有第二张文案表（裁决 3）。
    #[test]
    fn out_row_dto_drops_unknown_token_from_both_fields() {
        let d = out_row_dto(&out_row("dev-2", "failed", Some("totally-made-up"), None));
        assert_eq!(d.error_token, None);
        assert_eq!(d.error_copy, None);
        assert_eq!(d.state, "failed", "state 照常出界：未知 token 不许把整行变成不可见");
        // 送达行没有错误：两半都是 None，且 sentAt 带出去（「已送达 + 时刻」是卡片的终态）
        let ok = out_row_dto(&out_row("dev-3", "delivered", None, Some(1_715_758_447_950)));
        assert_eq!(ok.state, "delivered");
        assert_eq!(ok.error_token, None);
        assert_eq!(ok.sent_at, Some(1_715_758_447_950));
    }

    /// meta_json 坏掉（或 kind 是未来的东西）时：`kind` 以库里列为准，`fileName`/`text` 留 None，
    /// `raw` 兜住原文。卡片仍要能画出来（有状态、有大小），绝不因为标题取不到就不显示。
    #[test]
    fn out_row_dto_survives_unparsable_meta() {
        let mut r = out_row("dev-2", "queued", None, None);
        r.meta_json = "{ not json".into();
        let d = out_row_dto(&r);
        assert_eq!(d.kind, "file");
        assert_eq!(d.file_name, None);
        assert_eq!(d.text, None);
        assert_eq!(d.raw.as_deref(), Some("{ not json"));
        assert_eq!(d.total_size, 4096);
    }

    #[test]
    fn dtos_carry_device_uid() {
        let mut p = peer("dev-1", "A", true, None, None);
        p.device_uid = Some("uid-x".into());
        let v = peers_dto(&[p], &[]);
        assert_eq!(v[0].device_uid.as_deref(), Some("uid-x"));

        let d = crate::lan::discovery::Device {
            hostname: "lan-1".into(),
            display_name: "A".into(),
            ip: "1.2.3.4".into(),
            tcp: 7445,
            online: true,
            friend: false,
            last_seen_round: 0,
            circle_host: None,
            device_uid: Some("uid-y".into()),
        };
        assert_eq!(lan_peer_dto(&d, &[]).device_uid.as_deref(), Some("uid-y"));
    }

    fn lan_dev(host: &str, disp: &str, ip: &str, online: bool, friend: bool) -> crate::lan::discovery::Device {
        crate::lan::discovery::Device {
            hostname: host.into(),
            display_name: disp.into(),
            ip: ip.into(),
            tcp: 7445,
            online,
            friend,
            last_seen_round: 0,
            circle_host: None,
            device_uid: None,
        }
    }

    /// M5d：`circleHost` 要出界——前端合并两平面节点靠的就是这一格，缺席（`null`）即不并。
    /// `ip` 出界而 `tcp` 不出界的旧口径不变。
    #[test]
    fn lan_peer_dto_carries_circle_host() {
        let d = lan_peer_dto(
            &crate::lan::discovery::Device {
                circle_host: Some("dev-3".into()),
                ..lan_dev("lan-1", "One", "10.0.0.5", true, false)
            },
            &[],
        );
        assert_eq!(d.circle_host.as_deref(), Some("dev-3"));
        let ser = serde_json::to_string(&d).unwrap();
        assert!(ser.contains("\"circleHost\":\"dev-3\""), "{ser}");
        // 未入圈的观测不许合成一个空串：前端要能拿 null 判「不并」。
        let none = lan_peer_dto(&lan_dev("lan-2", "Two", "10.0.0.6", true, false), &[]);
        assert_eq!(none.circle_host, None);
        assert!(serde_json::to_string(&none).unwrap().contains("\"circleHost\":null"));
    }

    /// M5 T7 门：unread 按 hostname 挂（口径与 `peers_dto` 同源）；`ip` **要**出界（前端不显示但要可查），
    /// `tcp` 不许出界（协议实现细节，前端从不自己拨号）。
    #[test]
    fn lan_peer_dto_carries_unread_by_hostname() {
        let d = lan_peer_dto(&lan_dev("lan-1", "One", "10.0.0.5", true, false), &[("lan-1".to_string(), 3)]);
        assert_eq!((d.hostname.as_str(), d.unread), ("lan-1", 3));
        let ser = serde_json::to_string(&d).unwrap();
        assert!(ser.contains("\"displayName\":\"One\"") && ser.contains("\"friend\":false"), "{ser}");
        assert!(ser.contains("\"ip\":\"10.0.0.5\""), "ip 出界——钉它确实在: {ser}");
        assert!(!ser.contains("tcp"), "直连口不过界: {ser}");
        assert_eq!(lan_peer_dto(&lan_dev("lan-2", "Two", "10.0.0.6", false, true), &[]).unread, 0);
    }

    /// 两张弹窗载荷：字段逐一对得上，serde 出 camelCase。
    #[test]
    fn pending_and_invite_dtos_map_all_fields() {
        let p = pending_dto(&crate::lan::PendingMeta {
            id: "lt-1".into(),
            host: "lan-1".into(),
            disp: "One".into(),
            kind: "file".into(),
            name: Some("a.pdf".into()),
            size: 4096,
        });
        let ser = serde_json::to_string(&p).unwrap();
        assert!(ser.contains("\"kind\":\"file\"") && ser.contains("\"name\":\"a.pdf\"") && ser.contains("\"size\":4096"), "{ser}");
        assert!(!ser.contains("blob"), "服务端 tmp 路径不过界: {ser}");

        let i = invite_dto(&crate::lan::InviteMeta {
            host: "lan-2".into(),
            disp: "Two".into(),
            network_name: "oschat-aaaa1111".into(),
            code: "123456".into(),
        });
        let ser = serde_json::to_string(&i).unwrap();
        assert!(ser.contains("\"networkName\":\"oschat-aaaa1111\"") && ser.contains("\"code\":\"123456\""), "{ser}");
    }
}

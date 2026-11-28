// crates/app/src/update.rs
// 检查更新：只问 GitHub Releases 的「最新一条正式发布」，拿版本号和下载页，不下载、不解压、不装。
//
// 为什么不接 tauri-plugin-updater：那套只在桌面三端有安装器/签名链，Android 上根本没有对应的
// 自更新通道（应用商店之外要自己拉 APK + 用户里二次确认）。这里统一成「各端都查得到、给得出下载页」，
// 安装动作交给用户点链接——macOS 上是 dmg，Android 上是 APK，两端走同一套 API 与同一段文案。
//
// 为什么不走 api.github.com：那条接口对匿名调用是 60 次/小时/IP，一台机器连着点几次、
// 或者同一个出口 IP 后面还有别人，就会拿到 403「限流」。主路径改成读网页侧的固定跳转
// （https://github.com/<repo>/releases/latest → 302 → /releases/tag/vX.Y.Z），不受 API 配额影响；
// 发布说明才去补一刀 API，拿不到就算了（notes 留空），不影响「有没有新版」这个判断。
//
// 隐私面：这一发只带 User-Agent，不带 deviceUid、不带圈子网络名、不带任何本机标识。
// 它也是 app 里唯一一条主动出站到第三方（GitHub）的请求，且只在用户点「检查更新」时发。

use std::time::Duration;

/// 公开仓库坐标。改仓库名时只改这一格；`docs/DEVELOPMENT.md` 的发布一节引用同一个值。
pub const REPO: &str = "alleyfrost/os-chat";

const USER_AGENT: &str = concat!("oschat/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(8);

/// 检查结果。前端只认这四个字段，不解析 GitHub 的原始 JSON。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UpdateInfo {
    /// 当前安装的版本（来自 PackageInfo，与 Info.plist / APK versionName 同源）。
    pub current: String,
    /// 最新正式发布的版本（去掉 `v` 前缀）。
    pub latest: String,
    pub has_update: bool,
    /// GitHub Release 的网页地址——人点开就是下载页。
    pub url: String,
    /// 发布说明；空串表示这条 release 没写、或者这次没取到。
    pub notes: String,
}

#[derive(Debug, serde::Deserialize)]
struct Release {
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// 把 `v0.3.0` 这类 tag 变成可比较的三段数字。解析不了就回 `None`（前端保持「不判」，不误报）。
pub fn parse_version(raw: &str) -> Option<Vec<u64>> {
    let s = raw.trim();
    let s = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s);
    // 预发布后缀（-beta.1）不参与比较：正式版永远大于同号的预发布，这里只按数字段走。
    let core = s.split(['-', '+']).next().unwrap_or(s);
    if core.is_empty() {
        return None;
    }
    core.split('.')
        .map(|p| p.parse::<u64>().ok())
        .collect::<Option<Vec<u64>>>()
}

/// latest 是否严格大于 current。任一侧解析失败都回 false：宁可不说「有新版」，也不误报。
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 从 `/releases/latest` 的跳转地址里取出 tag。
/// 形如 `https://github.com/a/b/releases/tag/v0.2.0`；取不到就回 `None`。
pub fn tag_from_location(location: &str) -> Option<String> {
    let tag = location.trim().rsplit('/').next()?;
    if tag.is_empty() || tag == "latest" {
        return None;
    }
    Some(tag.to_string())
}

fn friendly_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        return "连不上 GitHub（超时）：检查网络后再试。".into();
    }
    if err.is_connect() {
        return "连不上 GitHub：检查网络后再试。".into();
    }
    format!("检查更新失败：{err}")
}

/// 主路径：读固定跳转拿 tag。`client` 必须关掉自动跟随重定向（`check` 里已这样建）。
pub async fn check_with(client: &reqwest::Client, current: &str) -> Result<UpdateInfo, String> {
    let latest_url = format!("https://github.com/{REPO}/releases/latest");
    let resp = client
        .get(&latest_url)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(|e| friendly_error(&e))?;

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err("仓库还没有发布记录。".into());
    }
    // 关掉跟随之后，正常情况就是 302。万一哪天 GitHub 直接 200（比如以后改成渲染页），
    // 也认：从 final URL 取 tag 不现实（没跟随），所以只认跳转头。
    let location = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok());
    let Some(tag) = location.and_then(tag_from_location) else {
        if status.is_success() {
            return Err("GitHub 的发布页没有跳转到具体版本，稍后再试。".into());
        }
        if status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            return Err("GitHub 限流了：过一会儿再试。".into());
        }
        return Err(format!("GitHub 回了 HTTP {status}。"));
    };

    let latest = tag
        .trim()
        .strip_prefix('v')
        .or_else(|| tag.trim().strip_prefix('V'))
        .unwrap_or(tag.trim())
        .to_string();

    // 发布说明是锦上添花：API 限流/超时/格式变化都不该让「有没有新版」失败。
    let notes = fetch_notes(client, &tag).await.unwrap_or_default();

    Ok(UpdateInfo {
        current: current.to_string(),
        has_update: is_newer(&latest, current),
        latest,
        url: format!("https://github.com/{REPO}/releases/tag/{tag}"),
        notes,
    })
}

/// 用带 `?` 的 API 取那一条 release 的正文；任何失败都回 `None`，由调用方当成「没写说明」。
async fn fetch_notes(client: &reqwest::Client, tag: &str) -> Option<String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/tags/{tag}");
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let release: Release = resp.json().await.ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    if release.html_url.is_empty() {
        return None;
    }
    Some(release.body.unwrap_or_default())
}

pub async fn check(current: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("检查更新失败：{e}"))?;
    check_with(&client, current).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_accepts_v_prefix_and_suffixes() {
        assert_eq!(parse_version("v0.2.0"), Some(vec![0, 2, 0]));
        assert_eq!(parse_version("0.2.1"), Some(vec![0, 2, 1]));
        assert_eq!(parse_version("v1.0.0-beta.2"), Some(vec![1, 0, 0]));
        assert_eq!(parse_version("nope"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn is_newer_compares_numerically_not_lexically() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        // 解析不了的任一侧：不误报
        assert!(!is_newer("latest", "0.2.0"));
        assert!(!is_newer("0.3.0", "dev"));
    }

    #[test]
    fn parse_release_trims_v_and_keeps_body() {
        let raw = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0",
            "body": "修了几处交互",
            "draft": false,
            "prerelease": false
        }"#;
        let r: Release = serde_json::from_str(raw).unwrap();
        assert_eq!(r.body.as_deref(), Some("修了几处交互"));
    }

    #[tokio::test]
    #[ignore = "打真实网络，手动跑：cargo test -p app --lib update -- --ignored"]
    async fn live_check_reaches_github() {
        let info = check("0.2.0").await.expect("live check");
        assert_eq!(info.latest, "0.2.0");
        assert!(!info.has_update);
        assert!(info.url.ends_with("/tag/v0.2.0"), "url = {}", info.url);
    }

    #[test]
    fn tag_from_location_reads_last_segment() {
        assert_eq!(
            tag_from_location("https://github.com/alleyfrost/os-chat/releases/tag/v0.2.0").as_deref(),
            Some("v0.2.0")
        );
        assert_eq!(tag_from_location("https://github.com/a/b/releases/latest"), None);
        assert_eq!(tag_from_location(""), None);
    }
}

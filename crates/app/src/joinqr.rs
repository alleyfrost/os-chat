//! 扫码加入圈子的载荷语法：`oschat://join?code=<6 位数字>`。
//!
//! 出码（所有者端）与扫码（加入端）共用这一条：编码与解析只此一份，避免两端拼法各自漂移。
//! host 用 `join`，与现有 `oschat://send` / `oschat://open` 同一套深链语法（desktop.rs::oschat_intake），
//! 查询串按 `Url::query_pairs` 解（与浏览器 `URLSearchParams` 同口径）。

/// 加入端认的 6 位纯数字（与 intro-svc 匹配码同形）。不接受就拒绝，不 trim、不猜。
pub fn is_join_code(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit())
}

/// 6 位码 → 二维码要承载的那串 URL；不是合法码就 None。
pub fn join_payload(code: &str) -> Option<String> {
    is_join_code(code).then(|| format!("oschat://join?code={code}"))
}

/// 扫到的串 → 6 位码；scheme/host/路径/码形任一不符都 None。
pub fn parse_join_code(url: &str) -> Option<String> {
    let u = tauri::Url::parse(url).ok()?;
    if u.scheme() != "oschat" || u.host_str()? != "join" {
        return None;
    }
    // 与 desktop.rs 的 oschat_intake 同一口径：路径段只许是斜杠。
    if !u.path().chars().all(|c| c == '/') {
        return None;
    }
    let mut code: Option<String> = None;
    for (k, v) in u.query_pairs() {
        if k == "code" && code.is_none() {
            code = Some(v.into_owned());
        }
    }
    code.filter(|c| is_join_code(c))
}

/// 6 位码 → 二维码 SVG（供所有者端展示）。非 6 位码回 None。
pub fn qr_svg(code: &str) -> Option<String> {
    let payload = join_payload(code)?;
    let qr = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    use qrcode::render::svg;
    Some(
        qr.render::<svg::Color>()
            .min_dimensions(240, 240)
            .dark_color(svg::Color("#111111"))
            .light_color(svg::Color("#ffffff"))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_code_is_exactly_six_ascii_digits() {
        assert!(is_join_code("123456"));
        assert!(is_join_code("000000"));
        for bad in ["12345", "1234567", "12345a", "a12345", "", " 123456", "123456 ", "１２３４５６"] {
            assert!(!is_join_code(bad), "「{bad}」不该判成合法码");
        }
    }

    #[test]
    fn payload_roundtrips_through_parser() {
        let url = join_payload("654321").expect("合法码必须能出载荷");
        assert_eq!(url, "oschat://join?code=654321");
        assert_eq!(parse_join_code(&url).as_deref(), Some("654321"));
        assert_eq!(join_payload("12345"), None, "非法码不出载荷");
    }

    #[test]
    fn parse_rejects_wrong_shape() {
        for bad in [
            "oschat://send?code=123456",
            "oschat://join/x?code=123456",
            "https://join?code=123456",
            "oschat://join?code=12345",
            "oschat://join?code=12345a",
            "oschat://join",
            "not a url",
        ] {
            assert_eq!(parse_join_code(bad), None, "「{bad}」不该被认成加入载荷");
        }
    }

    #[test]
    fn qr_svg_builds_for_valid_code_and_rejects_bad() {
        let svg = qr_svg("123456").expect("合法码必须能出 QR");
        assert!(svg.contains("<svg"), "应是一段 SVG，实为：{}", &svg[..svg.len().min(60)]);
        assert_eq!(qr_svg("12345"), None, "非 6 位码不出 QR");
    }

    #[test]
    fn parse_ignores_extra_query_and_takes_first_code() {
        assert_eq!(
            parse_join_code("oschat://join?x=1&code=112233&y=2").as_deref(),
            Some("112233")
        );
        // 键名大小写敏感：`CODE` 不是 `code`。
        assert_eq!(parse_join_code("oschat://join?CODE=112233"), None);
    }
}

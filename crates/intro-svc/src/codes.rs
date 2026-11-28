//! 匹配码/设备令牌生成 + 每 IP 滑动窗口限速器。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use rand::Rng;

/// 6 位数字码（允许前导零，均匀覆盖 000000..999999）。
/// UNIQUE 冲突重试由调用方执行（≤5 次）。
pub fn gen_code<R: Rng + ?Sized>(rng: &mut R) -> String {
    format!("{:06}", rng.random_range(0..1_000_000u32))
}

/// 32-hex device_token。CSPRNG：调用方传入 `rand::rng()`（ThreadRng = ChaCha12，
/// 操作系统熵源播种）或任何 `Rng` 实现。
pub fn gen_token<R: Rng + ?Sized>(rng: &mut R) -> String {
    let mut s = String::with_capacity(32);
    for _ in 0..16 {
        s.push_str(&format!("{:02x}", rng.random_range(0..=255u8)));
    }
    s
}

const MIN_WINDOW: Duration = Duration::from_secs(60);
const HOUR_WINDOW: Duration = Duration::from_secs(3600);

fn prune(q: &mut VecDeque<SystemTime>, now: SystemTime, window: Duration) {
    while let Some(&front) = q.front() {
        if now.duration_since(front).unwrap_or(std::time::Duration::ZERO) >= window {
            q.pop_front();
        } else {
            break;
        }
    }
}

/// O(keys) 全局清扫：窗口内无任何时间戳的 key 整体移除（1h 窗内为空 ⇒ 其分钟窗也空，
/// record 对两窗同一时间戳推送，q.1 ⊇ q.0）。防伪造 XFF 首值让 map 无界增长（I2 裁决）。
/// 只删 check/record 本就会判为过期的条目，放行/429 判定语义不变。
fn prune_stale_keys(
    map: &mut HashMap<String, (VecDeque<SystemTime>, VecDeque<SystemTime>)>,
    now: SystemTime,
) {
    map.retain(|_, q| {
        prune(&mut q.0, now, MIN_WINDOW);
        prune(&mut q.1, now, HOUR_WINDOW);
        !q.1.is_empty()
    });
}

/// 每 IP 双窗口（1 分钟 / 1 小时）滑动限速器。
///
/// brief 的 `check(ip, per_min, per_hour) -> bool` 只做「是否放行」；
/// 时间戳的登记拆到 `record`——三态测试要求 code_used 的重试确认不消耗配额
/// （见 api.rs `redeem` 注释），check+record 合一无法表达该语义。
///
/// `Windows` 抽别名仅为过 clippy `type_complexity`（该嵌套类型正是它建议「拆进 type 定义」的形态），
/// 语义与逐字内联元组完全一致。
type Windows = (VecDeque<SystemTime>, VecDeque<SystemTime>);

#[derive(Debug, Clone, Default)]
pub struct Limiter {
    inner: Arc<Mutex<HashMap<String, Windows>>>,
}

impl Limiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// 测试注入点（brief 提及；本套测试直接使用真实限额 3/min + 10/h，
    /// 语义以「429 出现在第 4 次 redeem」为准）。
    pub fn new_for_test() -> Self {
        Self::new()
    }

    /// 放行则返回 true；`per_min == 0` / `per_hour == 0` 视为该窗口不限。
    pub fn check(&self, ip: &str, per_min: u32, per_hour: u32) -> bool {
        if per_min == 0 && per_hour == 0 {
            return true;
        }
        let now = SystemTime::now();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        // 顺带全局清扫（code_used 豁免路径只 check 不 record，空 key 也在此回收）
        prune_stale_keys(&mut guard, now);
        let entry = guard.entry(ip.to_string()).or_default();
        prune(&mut entry.0, now, MIN_WINDOW);
        prune(&mut entry.1, now, HOUR_WINDOW);
        if per_min > 0 && entry.0.len() >= per_min as usize {
            return false;
        }
        if per_hour > 0 && entry.1.len() >= per_hour as usize {
            return false;
        }
        true
    }

    /// 登记一次尝试（两个窗口各推入一个时间戳，并顺带修剪过期项 + 清扫陈旧 key）。
    pub fn record(&self, ip: &str) {
        let now = SystemTime::now();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_stale_keys(&mut guard, now);
        let entry = guard.entry(ip.to_string()).or_default();
        entry.0.push_back(now);
        prune(&mut entry.0, now, MIN_WINDOW);
        entry.1.push_back(now);
        prune(&mut entry.1, now, HOUR_WINDOW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// I2：record 清扫——所有时间戳都已出 1h 窗（或为空）的 key 被整体移除，
    /// 窗口内仍有记录的 key 保留；check 的放行/429 判定不受清扫影响。
    #[test]
    fn record_prunes_keys_whose_newest_ts_is_outside_hour_window() {
        let l = Limiter::new();
        let old = SystemTime::now() - Duration::from_secs(3700);
        {
            let mut g = l.inner.lock().unwrap();
            // 陈旧 key：两窗时间戳都在 1h 之外
            g.insert(
                "stale".to_string(),
                (VecDeque::from([old]), VecDeque::from([old])),
            );
            // 空 key（check 建过、从未 record 成功）
            g.insert("empty".to_string(), (VecDeque::new(), VecDeque::new()));
        }
        l.record("fresh");
        let g = l.inner.lock().unwrap();
        assert!(g.contains_key("fresh"), "recent key kept");
        assert!(!g.contains_key("stale"), "out-of-window key evicted");
        assert!(!g.contains_key("empty"), "empty key evicted");
        // 清扫不改变在窗 key 的判定
        assert!(g.get("fresh").unwrap().1.len() == 1);
    }
}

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

/// 每 IP 双窗口（1 分钟 / 1 小时）滑动限速器。
///
/// brief 的 `check(ip, per_min, per_hour) -> bool` 只做「是否放行」；
/// 时间戳的登记拆到 `record`——三态测试要求 code_used 的重试确认不消耗配额
/// （见 api.rs `redeem` 注释），check+record 合一无法表达该语义。
#[derive(Debug, Clone, Default)]
pub struct Limiter {
    inner: Arc<Mutex<HashMap<String, (VecDeque<SystemTime>, VecDeque<SystemTime>)>>>,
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

    /// 登记一次尝试（两个窗口各推入一个时间戳，并顺带修剪过期项）。
    pub fn record(&self, ip: &str) {
        let now = SystemTime::now();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(ip.to_string()).or_default();
        entry.0.push_back(now);
        prune(&mut entry.0, now, MIN_WINDOW);
        entry.1.push_back(now);
        prune(&mut entry.1, now, HOUR_WINDOW);
    }
}

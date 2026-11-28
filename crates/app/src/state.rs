//! 进程内共享状态：一份 Arc 内部体，多处 clone。
//!
//! 为什么是 `Arc<Inner>`：`Osnet::stop(self)` 按值收，必须先 `Arc::try_unwrap` 取回内体
//! （Plan A run.rs 的裁决 5）。若泵任务各持一份 `Arc<Osnet>`，try_unwrap 必然失败、
//! 数据面停不干净。故：**只有 Hub 持 Osnet**，泵只拿 `Arc<Outbox>` / `Arc<Store>`。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // 中毒不 panic（同仓先例：osshare/src/outbox.rs lock_inflight）：取回 inner 继续读状态。
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 本窗口内活的圈子：组网 + 分享面的只读句柄。
pub struct Hub {
    pub cfg: osshare::config::SavedConfig,
    pub osnet: std::sync::Arc<osnet::Osnet>,
    pub store: std::sync::Arc<osshare::store::Store>,
    pub outbox: std::sync::Arc<osshare::outbox::Outbox>,
}

pub struct Inner {
    /// `OSCHAT_DATA_DIR` 或系统配置目录下的 oschat（osshare::config::data_dir）。
    pub dir: PathBuf,
    pub hub: Mutex<Option<Arc<Hub>>>,
    /// 分享面活体：收尾必须走 `SharePlane::stop` 的 outbox→server→prune 固定次序（Task 4 接线）。
    pub plane: Mutex<Option<osshare::plane::SharePlane>>,
    /// Task 1（M5）：App 启动即开的单例库（LAN pending 落收件箱不依赖已入圈）。
    /// 与 `Hub.store` 是同一 Arc——plane 通过 `attach_with_store` 收的就是这一份（不变式 1 的宿主面）。
    pub store: Mutex<Option<Arc<osshare::store::Store>>>,
    /// M5 Task 6：局域网面活体。起不来=降级（槽留 None，命令侧回 LAN_NOT_READY），圈子不受牵连。
    pub lan: Mutex<Option<Arc<crate::lan::LanService>>>,
    /// 本机设备唯一码（启动时解析一次，LAN 帧与注册共用）。
    pub uid: Mutex<String>,
    /// bootstrap 进行中：连点「加入圈子」不得起重复的 Osnet::start。
    pub booting: AtomicBool,
    /// 收尾已开跑：置真后 `bootstrap` 永久拒入（收尾与装配互斥）。
    pub shutting_down: AtomicBool,
    /// 恢复事实（SQLite 损坏重建）：`store:recovered` 事件的一次性兜底读法。
    pub recovered: AtomicBool,
    /// 最近一次 bootstrap 失败的人话（P4：只有 user_copy/friendly_error 出来的中文）。
    pub last_error: Mutex<Option<String>>,
    /// F-4（spec §9）：局域网面降级的表驱动人话（LAN_NOT_READY 一句；bind 上游原文只进日志）。
    /// launch 的 Err 分支写一次，`circle_status` 随读随带——「本机局域网不可用」的唯一出界通道。
    pub lan_error: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct AppState {
    pub(crate) inner: Arc<Inner>,
}

impl AppState {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                dir,
                hub: Mutex::new(None),
                plane: Mutex::new(None),
                store: Mutex::new(None),
                lan: Mutex::new(None),
                uid: Mutex::new(String::new()),
                booting: AtomicBool::new(false),
                shutting_down: AtomicBool::new(false),
                recovered: AtomicBool::new(false),
                last_error: Mutex::new(None),
                lan_error: Mutex::new(None),
            }),
        }
    }

    /// 命令侧统一入口：没就绪就返回固定中文（不 panic、不透传内部串）。
    pub fn hub(&self) -> Result<Arc<Hub>, String> {
        lock(&self.inner.hub)
            .clone()
            .ok_or_else(|| NET_NOT_READY.to_string())
    }

    pub fn set_error(&self, msg: Option<String>) {
        *lock(&self.inner.last_error) = msg;
    }

    pub fn error(&self) -> Option<String> {
        lock(&self.inner.last_error).clone()
    }

    /// F-4：LAN 降级人话的写读（同 `set_error` 口径：只允许表驱动中文进这只槽）。
    pub fn set_lan_error(&self, msg: Option<String>) {
        *lock(&self.inner.lan_error) = msg;
    }

    pub fn lan_error(&self) -> Option<String> {
        lock(&self.inner.lan_error).clone()
    }

    pub fn mark_booting(&self) -> bool {
        !self.inner.booting.swap(true, Ordering::Acquire)
    }

    pub fn boot_done(&self) {
        self.inner.booting.store(false, Ordering::Release);
    }

    /// 收尾开闸：置真后 bootstrap 的门永久关闭（只置真，永不清回）。
    pub fn begin_shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::Release);
    }

    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutting_down.load(Ordering::Acquire)
    }

    pub fn recovered(&self) -> bool {
        self.inner.recovered.load(Ordering::Acquire)
    }

    pub fn set_recovered(&self, v: bool) {
        self.inner.recovered.store(v, Ordering::Release);
    }

    pub fn dir(&self) -> PathBuf {
        self.inner.dir.clone()
    }

    pub fn has_hub(&self) -> bool {
        lock(&self.inner.hub).is_some()
    }

    /// 启动点开库后即调（Task 6 的 launch）：恢复事实顺带落 recovered 门。
    /// 之后 plane 经 `attach_with_store` 收同一份 Arc，命令侧与泵侧读的都是它。
    pub fn install_store(&self, store: Arc<osshare::store::Store>, recovered: bool) {
        *lock(&self.inner.store) = Some(store);
        self.set_recovered(recovered);
    }

    pub fn store(&self) -> Option<Arc<osshare::store::Store>> {
        lock(&self.inner.store).clone()
    }

    /// 本机设备唯一码：启动解析一次后写这里。
    pub fn install_uid(&self, uid: String) {
        *lock(&self.inner.uid) = uid;
    }

    pub fn uid(&self) -> String {
        lock(&self.inner.uid).clone()
    }

    pub fn has_store(&self) -> bool {
        lock(&self.inner.store).is_some()
    }

    /// PC-3：LAN 装上的查询位（重试环判 `lan_retry_needed` 用，不能直接取 `lan()` 拿 Arc——
    /// 那会多持一份 Arc 让 LanService 的 stop 路径难做）。
    pub fn has_lan(&self) -> bool {
        lock(&self.inner.lan).is_some()
    }

    /// M5 Task 6：LAN 面装槽（起不来就根本不调——None 即降级态）。
    pub fn install_lan(&self, lan: Arc<crate::lan::LanService>) {
        *lock(&self.inner.lan) = Some(lan);
    }

    pub fn lan(&self) -> Option<Arc<crate::lan::LanService>> {
        lock(&self.inner.lan).clone()
    }

    /// 装配成功：Hub 进状态，plane 的拥有权进 plane 槽（它按值被 `stop`，不能被克隆）。
    pub fn install_hub(&self, hub: Arc<Hub>, plane: osshare::plane::SharePlane) {
        *lock(&self.inner.plane) = Some(plane);
        *lock(&self.inner.hub) = Some(hub);
    }

    /// 收尾用：一次把两个槽**取走**。返回 None = 从没装配成功过，无事可做。
    pub fn take_for_shutdown(&self) -> Option<(Option<osshare::plane::SharePlane>, Arc<Hub>)> {
        // 两个槽由 `install_hub` 成对写入，先取 hub 才能保证「早退时 plane 必为 None」
        // （反序会在假想的 hub 空/plane 有态下无声丢掉一个活 SharePlane，绕过 stop 次序）。
        let hub = lock(&self.inner.hub).take()?;
        let plane = lock(&self.inner.plane).take();
        Some((plane, hub))
    }
}

/// 未入网/未就绪时给 UI 的唯一一句人话（Task 5 的泄露钉测要求它不含内部术语）。
pub const NET_NOT_READY: &str = "还没有连上圈子，正在重试；也可以先创建或加入一个圈子";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_slot_roundtrip() {
        let s = AppState::new(std::path::PathBuf::from("/tmp/oschat-uid-slot"));
        assert_eq!(s.uid(), "");
        s.install_uid("uid-x".into());
        assert_eq!(s.uid(), "uid-x");
    }

    /// app 的状态体必须能在多份 clone 间共享：main.rs 的 Builder、setup 闭包、
    /// RunEvent::Exit 闭包各拿一份，但 hub 只能有一份（Osnet::stop 按值收 Arc 内体）。
    #[test]
    fn app_state_is_a_shared_arc_handle() {
        let a = AppState::new(PathBuf::from("/tmp/oschat-app-state"));
        let b = a.clone();
        assert!(Arc::ptr_eq(&a.inner, &b.inner));
        assert!(b.hub().is_err(), "未 bootstrap 前不得有 hub");
    }

    /// 锁中毒不许 panic：pump 任务若在 panic 里持有过 outbox 锁，命令侧还得能读状态。
    /// （上一份 brief 的 lock 实现会 panic，与这条钉测自相矛盾——已按 outbox.rs
    /// lock_inflight 型改为 into_inner，见执行报告的 override 3。）
    #[test]
    fn poisoned_lock_yields_the_inner_value() {
        // Mutex 用 Arc 共享：原样 `Mutex::new(7u8)` move 进线程后主线程再也碰不到 m
        // （brief 原文即此隐患，未及跑就写不出断言）；`lock()` 经 Deref 仍收 &Mutex，语义不变。
        let m = std::sync::Arc::new(std::sync::Mutex::new(7u8));
        let m2 = m.clone();
        let t = std::thread::spawn(move || {
            let _g = m2.lock().unwrap();
            panic!("poison on purpose");
        });
        let _ = t.join();
        assert!(m.is_poisoned(), "上游线程 panic 后 Mutex 必须处于中毒态");
        assert_eq!(*lock(&m), 7u8, "中毒锁要能取回 inner 值而不是 panic");

        let state = AppState::new(PathBuf::from("/tmp/oschat-app-poison"));
        state.set_error(Some("x".into()));
        assert_eq!(state.error().as_deref(), Some("x"));
        state.set_error(None);
        assert_eq!(state.error(), None);
    }

    /// M5 Task 1：store 槽的安装/读回。钉三件事——启动前空、install 后读得到同一实例
    /// （命令侧与泵侧不能各自拿副本，那是 Arc<Store> 单例不变式的宿主面）、
    /// 恢复事实随 install 落进 recovered 门（Task 6 的启动点开库后靠它发事件）。
    #[tokio::test]
    async fn store_slot_roundtrip() {
        let dir = std::env::temp_dir().join(format!("oschat-app-store-slot-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let s = AppState::new(dir.clone());
        assert!(!s.has_store(), "没装就是没装——bootstrap 不许猜");

        let osshare::store::Opened { store, recovered } =
            osshare::store::Store::open(&dir).await.unwrap();
        s.install_store(Arc::new(store), recovered);
        assert!(s.has_store());
        assert!(!s.recovered(), "干净目录的安装事实里 recovered 是 false");
        let a = s.store().unwrap();
        let b = s.store().unwrap();
        assert!(Arc::ptr_eq(&a, &b), "store() 两次拿到的必须是同一个 Arc");
        std::fs::remove_dir_all(&dir).ok();
    }
}

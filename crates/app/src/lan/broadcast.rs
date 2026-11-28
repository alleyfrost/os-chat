//! 扫描的广播腿：把 ping/bye 发到**每个可用网段自己的定向广播地址**，而不是只发 255.255.255.255。
//!
//! 为什么只发 255.255.255.255 不够（M5c-B 的真机根因）：那一地址走的是**默认路由**，
//! 默认路由在 VPN/TUN 口（macOS 上实测是 utun4）时 `sendto` 直接 `EADDRNOTAVAIL`——
//! 一发就失败，本机永远扫不到人。而同一台机器上热点网段的定向广播 `192.168.43.255:7444`
//! 实测能发出去并收到两端应答。定向广播按接口算，与默认路由无关，正是 LocalSend 那类工具
//! 在混合网络里仍然能发现设备的原因。
//!
//! 枚举接口用 `libc::getifaddrs`（Android bionic 与 macOS 都支持，无需 MulticastLock，
//! 因此不动 M3b 的权限白名单）。算术与筛选全在这里的纯函数里，真实 FFI 只有 `list_ifaces()` 一处。

use std::net::{Ipv4Addr, SocketAddr};

/// 一个接口的 IPv4 地址、子网掩码，以及它的链路层到底能不能广播。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Iface {
    pub name: String,
    pub addr: Ipv4Addr,
    pub netmask: Ipv4Addr,
    /// 链路层有 `IFF_BROADCAST`（`ip addr` 里那面 BROADCAST 旗）。utun/rmnet 这类点对点隧道没有：
    /// 它们没有链路广播语义，按其掩码算出的「广播地址」其实是隧道里别人的地址。
    /// 真机读数（M5c-B 探针）：macOS 挂着 VPN 时 `utun4 = 10.20.0.1/255.255.255.252`——
    /// 不加这条判据就会把发现帧发到 `10.20.0.3`，等于把本机设备号与显示名漏给 VPN 对端。
    pub link_broadcast: bool,
}

/// 本机所有接口的**全局**广播地址：默认路由不是 TUN 时它就是传统那条腿，
/// 是 TUN 时它会 `EADDRNOTAVAIL`——所以只当 best-effort，不当中流。
pub fn limited_broadcast(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::BROADCAST, port))
}

/// 该接口的定向广播地址：`addr | !mask`。
///
/// 两种掩码没有链路广播可算：`/32`（点对点/主机路由，utun 上常见——发给「自己那一个地址」
/// 不是广播，发出去只会得到一份无意义单播）与全零掩码（不是合法接口态，宁可判无）。
pub fn directed_broadcast(addr: Ipv4Addr, netmask: Ipv4Addr) -> Option<Ipv4Addr> {
    if netmask == Ipv4Addr::new(255, 255, 255, 255) || netmask.is_unspecified() {
        return None;
    }
    Some(Ipv4Addr::from(u32::from(addr) | !u32::from(netmask)))
}

/// 一轮扫描/告别该发往的全部定向广播目的（不含 255.255.255.255，那条由 `limited_broadcast` 单列）。
///
/// 排除口径：回环（127/8，发给它是自影帧）、链路本地（169.254/16，DHCP 没拿到地址时的临时态，
/// 那个网段上没有对端）、没有 `IFF_BROADCAST` 的隧道口（utun/rmnet——掩码算得出地址，但那里
/// 是 VPN 对端而不是局域网对端）、`/32` 与非法掩码（`directed_broadcast` 判 None）、以及重复目的
/// （同网段多地址 / 接口别名不许把同一帧发 N 遍）。
pub fn directed_targets(ifaces: &[Iface], port: u16) -> Vec<SocketAddr> {
    let mut out: Vec<SocketAddr> = Vec::new();
    for i in ifaces {
        if !i.link_broadcast {
            continue;
        }
        if i.addr.is_loopback() || i.addr.is_link_local() || i.addr.is_unspecified() {
            continue;
        }
        let Some(bc) = directed_broadcast(i.addr, i.netmask) else { continue };
        let dst = SocketAddr::from((bc, port));
        if !out.contains(&dst) {
            out.push(dst);
        }
    }
    out
}

/// 一轮扫描/告别该发往的全部目的：**定向腿 + 最后一条全局广播**。
/// 全局那条在 VPN/TUN 默认路由的机器上会 `EADDRNOTAVAIL`，它是 best-effort 的补充；
/// 定向腿才是热点网段里真正到得了对端的那条。接口枚举失败→只剩全局一条，行为退回修复前。
pub fn legs(port: u16) -> Vec<SocketAddr> {
    let mut out = directed_targets(&list_ifaces(), port);
    out.push(limited_broadcast(port));
    out
}

/// 真实接口枚举：Unix 系（含 Android/macOS）走 libc FFI；Windows 走 `if-addrs`
/// （内部是 GetAdaptersAddresses，不引入 libc 那套 Unix 专有符号）。两路失败都回空表，
/// 调用方只少几条定向腿，不影响主路。
#[cfg(not(windows))]
pub fn list_ifaces() -> Vec<Iface> {
    let mut out = Vec::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return out;
    }
    let mut cur = head;
    while !cur.is_null() {
        let it = unsafe { &*cur };
        if let Some(addr) = v4(it.ifa_addr) {
            out.push(Iface {
                name: cstr(it.ifa_name),
                addr,
                netmask: v4(it.ifa_netmask).unwrap_or(Ipv4Addr::UNSPECIFIED),
                link_broadcast: (it.ifa_flags as u64) & (libc::IFF_BROADCAST as u64) != 0,
            });
        }
        cur = it.ifa_next;
    }
    if !head.is_null() {
        unsafe { libc::freeifaddrs(head) };
    }
    out
}

/// `sockaddr` → IPv4：非 AF_INET（AF_LINK 的 en0 硬件地址那条、AF_INET6 那条）一律 None。
#[cfg(not(windows))]
fn v4(sa: *mut libc::sockaddr) -> Option<Ipv4Addr> {
    if sa.is_null() || unsafe { (*sa).sa_family } as libc::c_int != libc::AF_INET {
        return None;
    }
    // AF_INET 的 sockaddr 一定能按 sockaddr_in 读（BSD/macOS 只是多一个 sa_len 前缀字节）。
    let sin = unsafe { &*(sa as *const libc::sockaddr_in) };
    Some(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)))
}

#[cfg(not(windows))]
fn cstr(p: *const libc::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Windows 接口枚举。广播地址由 `if-addrs` 按掩码算出（对应 Unix 那侧的
/// `IFF_BROADCAST` 旗）；点对点/隧道口没有广播地址，`link_broadcast=false`，
/// 与 Unix 路径的排除口径一致。
#[cfg(windows)]
pub fn list_ifaces() -> Vec<Iface> {
    let mut out = Vec::new();
    let Ok(list) = if_addrs::get_if_addrs() else {
        return out;
    };
    for it in list {
        if let if_addrs::IfAddr::V4(v4) = it.addr {
            out.push(Iface {
                name: it.name,
                addr: v4.ip,
                netmask: v4.netmask,
                link_broadcast: v4.broadcast.is_some(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    fn iface(name: &str, addr: &str, mask: &str) -> Iface {
        Iface { name: name.into(), addr: v4(addr), netmask: v4(mask), link_broadcast: true }
    }

    /// 点对点隧道口（没有 IFF_BROADCAST）：真机 utun4 就是这一类，掩码还是 /30 不是 /32。
    fn tunnel(name: &str, addr: &str, mask: &str) -> Iface {
        Iface { link_broadcast: false, ..iface(name, addr, mask) }
    }

    #[test]
    fn directed_broadcast_follows_the_netmask_not_the_class() {
        // 热点网段：本机 192.168.43.182/24 → 定向广播 .255（真机实测这条能发能收）
        assert_eq!(directed_broadcast(v4("192.168.43.182"), v4("255.255.255.0")), Some(v4("192.168.43.255")));
        // /26 这种非自然边界必须按掩码算，按「C 类=255」糊会打到隔壁子网
        assert_eq!(directed_broadcast(v4("10.0.0.5"), v4("255.255.255.192")), Some(v4("10.0.0.63")));
        assert_eq!(directed_broadcast(v4("172.16.5.9"), v4("255.255.0.0")), Some(v4("172.16.255.255")));
    }

    #[test]
    fn point_to_point_and_silently_bad_masks_have_no_broadcast() {
        assert_eq!(directed_broadcast(v4("10.10.0.2"), v4("255.255.255.255")), None, "/32（utun 常见）没有链路广播");
        assert_eq!(directed_broadcast(v4("192.168.43.182"), v4("0.0.0.0")), None, "全零掩码不是接口态");
    }

    #[test]
    fn targets_skip_loopback_link_local_and_host_routes() {
        let ifaces = vec![
            iface("lo0", "127.0.0.1", "255.0.0.0"),
            iface("en0", "192.168.43.182", "255.255.255.0"),
            iface("pdp_ip0", "169.254.7.7", "255.255.0.0"),
            iface("utun4", "10.10.0.2", "255.255.255.255"),
        ];
        assert_eq!(
            directed_targets(&ifaces, 7444),
            vec![SocketAddr::from((v4("192.168.43.255"), 7444))],
            "只留真正有对端的那条腿"
        );
    }

    #[test]
    fn duplicate_targets_are_sent_to_once() {
        // 同网段两个地址（别名/双栈残留）会把同一帧发两遍：对端两记 pong，登记环多走一次刷新
        let ifaces = vec![
            iface("en0", "192.168.43.182", "255.255.255.0"),
            iface("en0:1", "192.168.43.9", "255.255.255.0"),
        ];
        assert_eq!(directed_targets(&ifaces, 7444).len(), 1);
    }

    #[test]
    fn tunnel_interfaces_without_link_broadcast_are_not_legs() {
        // 真机读数：VPN 起来后 utun4 = 10.20.0.1/255.255.255.252 且没有 IFF_BROADCAST。
        // 按掩码算它会得到 10.20.0.3 这条「定向广播」——那是隧道对端，发现帧发过去
        // 等于把本机设备号与显示名漏给 VPN，且那个地址上根本没有我们要找的对端。
        let ifaces = vec![
            iface("en0", "192.168.43.182", "255.255.255.0"),
            tunnel("utun4", "10.20.0.1", "255.255.255.252"),
        ];
        assert_eq!(
            directed_targets(&ifaces, 7444),
            vec![SocketAddr::from((v4("192.168.43.255"), 7444))],
            "隧道口的掩码算得出地址，但它没有链路广播语义"
        );
    }

    #[test]
    fn real_interfaces_yield_only_real_broadcast_legs() {
        // FFI 那半截的门：枚举不许崩、也不许把自影地址当对端递出去。
        // 无 IPv4 接口的环境（沙箱/CI）拿到空表——断言空真，照样成立。
        let ifaces = list_ifaces();
        assert!(
            ifaces.iter().all(|i| !i.name.is_empty()),
            "getifaddrs 给出的每条都该有接口名：{ifaces:?}"
        );
        for t in directed_targets(&ifaces, 7444) {
            let ip = t.ip().to_string();
            assert!(!ip.starts_with("127."), "回环网段进了目的表：{ip}");
            assert!(!ip.starts_with("169.254."), "链路本地进了目的表：{ip}");
            assert_ne!(ip, "255.255.255.255", "全局广播由 limited_broadcast 单列，不重复");
        }
    }

    #[test]
    fn legs_always_keep_the_global_broadcast_leg() {
        // 定向腿一条都算不出来（接口枚举失败/机器只有 /32）也不许变成「什么都不发」：
        // 少了全局那条，修复前的环境反而彻底静默。
        let global = limited_broadcast(7444);
        assert!(legs(7444).contains(&global), "{:?}", legs(7444));
    }
}

// crates/app/ui/src/host.js
// 「窗口这台机器能做的事」的注入缝：选文件、另存目录、拖拽进窗。
// 和 ipc.js 同一套纪律——本文件**不** import 任何东西，`open`/`save`/`onDragDropEvent` 由 main.js 注进来，
// 于是它能在 node --test 里被假实现驱动（裁决 I）。组件只 inject('host')，永远碰不到 @tauri-apps/api。

export function makeHost({ openDialog, saveDialog, onDragDrop, confirmDialog, writeClipboard }) {
  return {
    // 附件：可以多选，交出去的是**一串本机字符串**而不是 File 对象——webview 不读内容，
    // 读的是 Rust 侧（Plan A 的 Job::file 流式算 sha256+size）。
    // 形状随平台：桌面是绝对路径，Android 是 `content://` URI（官方 dialog 插件回 uri.toString()）。
    // 两者的差别由 Rust 判（platform::is_content_uri），前端不猜、也不加分支。
    // M4f 开多选：`multiple: true` 显式下传，Android 的 DialogPlugin.kt:80 把它喂给
    // Intent.EXTRA_ALLOW_MULTIPLE；回包按 multiple 分叉成数组（OpenResponse::Files），单串兜成一条。
    // 取消也是平台分叉：桌面（rfd）resolve `null`，Android 的 `DialogPlugin.kt:98` 是
    // `invoke.reject("File picker cancelled")`。两个调用点（Composer.vue:52 / Conversation.vue:58）
    // 都没有 try/catch，所以 reject 必须在这一层收成「没选」——本文件的纪律就是认不出的形状当没选。
    // 代价：插件的其它 reject（`Failed to pick files`、provider 读失败）也一起变哑。今天这两支
    // 同样只会在 webview 控制台里没人接，所以不算倒退；要分清真失败得给 host 开一条 error 通道，登记下一档。
    async pickPaths() {
      let p
      try {
        p = await openDialog({ multiple: true, directory: false })
      } catch (err) {
        return []
      }
      if (p == null) return []
      const arr = Array.isArray(p) ? p : [p]
      return arr.filter((x) => typeof x === 'string' && x.length > 0)
    },

    // 另存：把条目里的文件名当建议名递进去（defaultPath 不是目录时就是保存面板的文件名输入框）。
    // 目标目录由系统面板决定，Rust 侧再检查「不许存回数据目录」（Task 5 的 outside_data_dir）。
    // 取消那一支同 pickPaths：Android 的 `saveFileDialogResult`（`DialogPlugin.kt:237`）也是 reject。
    async chooseDest(name) {
      let p
      try {
        p = await saveDialog({ defaultPath: name })
      } catch (err) {
        return null
      }
      return typeof p === 'string' && p.length > 0 ? p : null
    },

    // 剪贴板：匹配码、虚 IP、文本气泡共用这一条出口。
    // 主路径是 webview 的 navigator.clipboard（点击是用户手势，WKWebView 里可用）；
    // 测试或受限上下文经 writeClipboard 注入假实现——组件不直接碰 navigator，与 ipc 同一条纪律。
    async copyText(text) {
      const s = String(text ?? '')
      if (!s) return false
      try {
        if (writeClipboard) {
          await writeClipboard(s)
          return true
        }
        if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
          await navigator.clipboard.writeText(s)
          return true
        }
      } catch (err) {
        // 权限被拒 / 非安全上下文：落到「没复制成」，由调用方给一句人话。
      }
      return false
    },

    // 确认面板：删除/退圈/接受请求都是不可逆或跨设备动作，弹一次系统确认。
    // confirmDialog 由 main.js 注入 @tauri-apps/plugin-dialog 的 confirm。
    // 按钮文案一律显式给中文：不传时插件会落到系统默认，Android 上渲染成英文 `Ok` / `Cancel`
    // （M3b 登记项 4，`u48`/`u49` 截图可见），所以这里不能让任何一条走缺省。
    async confirm(message, okLabel = '确定', cancelLabel = '取消') {
      return confirmDialog ? confirmDialog(message, { okLabel, cancelLabel }) : true
    },

    // 拖拽：四类 DragDropEvent 归一成 {phase, paths}。over/leave 在类型定义里**没有** paths 字段，
    // 所以 paths 一律兜成数组；认不出的 type 当 leave——宁可收起遮罩，也不要在发不出去时还画着「松手就发」。
    //
    // 字段住在 `ev.payload` 而不是 `ev` 顶层：真包（@tauri-apps/api 2.12.2）在 onDragDropEvent 的 rewrap
    // 里做 `e({...t, payload:{type:'enter', paths:t.payload.paths, position: new PhysicalPosition(...)}})`，
    // 于是消费方拿到的是 `payload.type`/`payload.paths`。上一版按顶层读导致 F-1（遮罩不亮、松手不发送）。
    async onDrop(handler) {
      return onDragDrop((ev) => {
        const p = ev && ev.payload
        const t = p && p.type
        const phase = t === 'enter' || t === 'over' || t === 'drop' ? t : 'leave'
        handler({ phase, paths: Array.isArray(p && p.paths) ? p.paths : [] })
      })
    },
  }
}

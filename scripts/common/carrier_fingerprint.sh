#!/usr/bin/env bash
# 载体新鲜度的**字节面判据**：一条用户可见文案常量在二进制里是裸 UTF-8 字面量，
# strip 掉符号表也拿得掉它——所以「包里是不是这批字节」第一次有了一个能判红、且不随 strip 失效的判据。
#
# 为什么不是 §15.2 那枚 `nm` 符号探针：符号名只在 debug 取得到，release 自 `6a6d138` 起剥干净
# （恒红）、桌面 `.app` 连 `durability` 这个词都取不出（恒 0，见 §15.2 第三点）。
# 反过来 `strings -a` 也不合用——它默认只打 ASCII 连续段，中文常量整个看不见。
# `grep -aF` 直接吃裸字节，三枚载体（debug `.so` / release `.so` / 桌面 Mach-O）实测都能取（M4z §18.1）。
#
# 两条串各判一件事，缺一条就换一句人话，不许混成「探针没取到」：
# - `FP_ANCHOR` 是**上一批就已存在**的文案：它命中证明取面这条路是通的。它为 0 时，
#   下面那句「早于本批」的读法不成立，得报「取面失败」而不是让载体背锅。
# - `FP_BATCH` 是**最近一次动用户可见文案时新增**的那条：它为 0 就说明这枚载体早于那一批。
#   这条判据是单调的新鲜度地板——后来的批次只要不再动文案就不必换串；一旦动了，换这一格。
FP_ANCHOR='对方拒绝接收'
FP_BATCH='文件在传输途中损坏'

# 用法：assert_carrier_fingerprint <载体里的二进制> <标签>
# 被 source，不独立跑；失败即 exit 1（调用方的门语义就是红）。
assert_carrier_fingerprint() {
  local bin=$1 tag=$2 anchor batch
  test -s "$bin" || { echo "$tag 载体不存在或空文件：$bin——判据没有载体"; exit 1; }
  # grep -c 而不是 -q：首命中即关管道会让上游收 SIGPIPE(141)，pipefail 下是假红。
  # LC_ALL=C：不按 locale 断字符，按字节找那串 UTF-8。
  anchor=$(LC_ALL=C grep -aFc "$FP_ANCHOR" "$bin" 2>/dev/null || true)
  batch=$(LC_ALL=C grep -aFc "$FP_BATCH" "$bin" 2>/dev/null || true)
  echo "$tag 载体指纹：锚点「${FP_ANCHOR}」=$anchor 本批「${FP_BATCH}」=$batch"
  test "${anchor:-0}" -gt 0 || {
    echo "$tag 连锚点文案都取不到（$bin）——这是**取面失败**，不能读成「载体旧」：
      要么这条路径不是真载体，要么 grep 的字节面在这份产物上不通（换探针，别改判据）"; exit 1; }
  test "${batch:-0}" -gt 0 || {
    echo "$tag 载体里没有本批文案（锚点有、本批无）——包里封的是 $FP_BATCH 这条改动之前的字节，
      重编这一发没带上它（这条就是 U144 要的那格能判红的证据）"; exit 1; }
}

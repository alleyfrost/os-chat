# 内部设计文档（不在公开树）

公开仓库是发布镜像：设计稿、实施计划、验收台账与真机日志都在开发仓里，不随公开树发布。

留这个占位，是为了让两处引用仍然可解析：`docs/DEVELOPMENT.md` 指向 `docs/superpowers/specs/`、
`plans/` 与部署文档；`crates/osnet/tests/archive_hygiene.rs` 要求 `docs/` 里至少有一处
`network_secret_digest` 的书写点——这里用脱敏占位 `Some([摘要已脱敏])`，不含数字。

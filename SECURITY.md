# 安全说明

Skill Loom 会在本机修改 CC Switch 的技能记录、技能目录及其他 Agent 的技能链接或副本。

**报告漏洞：** 请通过 GitHub Security Advisories 私密报告，不要在公开 Issue 中附带令牌、个人路径或真实技能库。

## 使用注意
- 仅在 Windows x64 验证；未知版本、未知数据库结构的 CC Switch 不允许管理写入。
- 请先备份 `~/.cc-switch` 与 `~/.skillsmgr`；不要同时用 CC Switch 和本工具修改同一技能。
- 技能内容来自第三方，可能包含指令或脚本。安装或更新前确认信任来源；本工具不执行安装钩子，但 Agent 使用技能时可能执行其中脚本。
- 市场榜单、头像与更新检查访问 skills.sh 和 GitHub，可能受限流或网络影响。
- 本工具不收集遥测，不内置模型，不读取 API 密钥。

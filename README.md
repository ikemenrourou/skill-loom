# Skill Loom · 全局技能管理器

一个 Windows 桌面工具，用来查看、整理和部署本机各编码 Agent 的全局技能（Agent Skills）。

> 非 CC Switch 官方项目。当前为预发布版，仅支持 Windows x64，需要 WebView2。

## 界面预览

![技能库：Agent 部署矩阵与中英文技能说明](docs/screenshots/library.png)

![技能市场：热门仓库与多榜单](docs/screenshots/market.png)

<details>
<summary>深色主题</summary>

![深色主题的技能库](docs/screenshots/library-dark.png)

</details>

> 以上截图使用演示数据。

## 下载

- 桌面应用：发布页下载 `Skill-Loom-v0.3.0-windows-x64.zip`，解压后运行 `skill-loom.exe`。
- 命令行 / Agent 入口：同一压缩包中的 `skillsmgr.exe`。

## 它能做什么

- **看清现状**：扫描 CC Switch 的技能库（`~/.cc-switch/skills` 及其数据库）和常见 Agent 的全局技能目录，区分已部署、未部署、外部占用、共享同名与失效链接。
- **直接管理**：点击应用列的勾选框即可启停技能；多选后可批量部署到多个 Agent。
- **中文辅助**：英文技能名旁显示中文短名（可在设置里关闭），技能说明可切换原文/中文；搜索支持中英文。
- **组合包**：把某个任务需要的技能和目标 Agent 存成一组。撤回只移除本包新增且未被改动的部署。
- **技能市场**：浏览 skills.sh 的热门仓库、总安装榜、近 4 周、24 小时趋势和小时热度，从仓库挑选技能安装。
- **技能更新**：检查 GitHub 上游更新，确认后更新；定时检查默认关闭，仅对逐项授权的技能自动更新。

## 安装和使用

1. 确认系统已安装 WebView2（Windows 11 自带）并已安装 CC Switch。
2. 解压发布包到任意目录（可包含空格或中文），双击 `skill-loom.exe`。
3. 首次打开会扫描全局技能；点技能名打开详情，点应用图标按已部署筛选，点「Agent 列」调整列。
4. 启停技能前请确认没有其他工具同时修改技能库。首次使用建议先备份 `~/.cc-switch`。

### 限制

- 需要 CC Switch 使用 `cc_switch` 私有库并保持已验证的数据库版本（31）；其他情况会限制管理操作。
- 仅管理全局技能，不处理项目级（`<项目>/.claude/skills` 等）技能。
- 「近 4 周」是公开榜单样本中四个周数据点之和，不是全站 30 天下载量；估算时间会标 ≈。
- 本工具不内置 LLM，不读取 API 密钥；译文只保存在本机。
- 不含应用自动升级。

## 命令行（Agent 友好）

```text
skillsmgr --help
skillsmgr list --scope managed
skillsmgr list --scope issues
skillsmgr enable <key> --agent claude,codex,pi
skillsmgr disable <key> --agent pi
skillsmgr pack-save "Web 游戏开发" <key> <key> --agent pi,codex
skillsmgr pack-on "Web 游戏开发"
skillsmgr pack-off "Web 游戏开发"
skillsmgr board --scope weeks
skillsmgr check-updates
```

安装、启停、导入、组合包变更默认只预览，返回 `items` 和 `token`；追加 `--apply <token>` 才会执行。详见 `skillsmgr --help`。

## 数据与隐私

- 读写 CC Switch 的 `~/.cc-switch/cc-switch.db` 与 `~/.cc-switch/skills/`（仅在已核验的版本上执行管理操作）。
- 译文、忽略名单、部署归属、偏好与备份保存在 `~/.skillsmgr/`。
- 网络访问：skills.sh（市场/榜单）、GitHub（安装、头像、更新检查）；不需要账户或 API 密钥，头像可在设置中关闭。
- 卸载程序不会自动删除已部署技能或本工具数据；备份位于 `~/.skillsmgr/backups/`。

## 开发与构建

需要 Node.js、pnpm、Rust 工具链、VS Build Tools（C++ 桌面开发）和 WebView2。

```sh
pnpm install --frozen-lockfile
pnpm build
pnpm tauri dev
cd src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --lib
cargo test --locked --lib -- --include-ignored  # 含联网测试，仅写临时目录
cargo build --locked --release --bins --features tauri/custom-protocol
```

产物位于 `src-tauri/target/release`。

## 许可与致谢

本项目采用 MIT 许可证，见 [LICENSE](LICENSE)。第三方声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)；Agent 图标来自 [xingkongliang/skills-manager](https://github.com/xingkongliang/skills-manager)。界面与交互参考了 CC Switch、Magpie / Skill Shelf 等开源项目的理念。

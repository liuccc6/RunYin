<div align="center">

<img src="icons/128x128.png" width="88" height="88" alt="润音 RunYin Logo" />

# 润音 · RunYin

**献给喜欢把音乐留在本地、热爱真无损音质的听歌党**  
一款基于 **纯 Rust + Tauri v2 + Windows WASAPI** 打造的超轻量本地无损音乐播放器

[![Release](https://img.shields.io/github/v/release/liuccc6/RunYin?color=ff4d5a&label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC)](https://github.com/liuccc6/RunYin/releases)
[![Downloads](https://img.shields.io/github/downloads/liuccc6/RunYin/total?color=10b981&label=%E4%B8%8B%E8%BD%BD%E9%87%8F)](https://github.com/liuccc6/RunYin/releases)
[![Stars](https://img.shields.io/github/stars/liuccc6/RunYin?color=fbbf24&label=Star)](https://github.com/liuccc6/RunYin/stargazers)
[![License: MIT](https://img.shields.io/badge/License-MIT-38bdf8.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D6.svg)](https://github.com/liuccc6/RunYin/releases)

**[⬇️ 立即下载安装版 / 绿色版](https://github.com/liuccc6/RunYin/releases)** · **[✨ 核心亮点](#-为什么选择润音-runyin)** · **[🖼️ 界面预览](#-实机界面预览)** · **[💬 联系作者与赞赏](#-联系作者与赞赏支持)**

</div>

---

## 💡 为什么选择润音 RunYin？

如果你也习惯把心爱的 **FLAC / WAV / APE / DTS / DSD** 无损音乐珍藏在自己的本地硬盘里——不想忍受流媒体动辄下架变灰、会员套娃和伪无损压缩，又觉得传统播放器难看难折腾、Electron 播放器动辄吃掉 500MB 内存，**润音 RunYin 就是为你而生的下一代本地无损播放器**：

| 对比维度 | 🎵 润音 RunYin（Rust 原生） | foobar2000 | Electron 类播放器 | 在线音乐 App 本地模式 |
| :--- | :---: | :---: | :---: | :---: |
| **内存占用** | **~28 MB 极轻运行** | ~30~80 MB | 400~800 MB | 300~700 MB |
| **无损音频直通** | **纯 Rust + WASAPI 直通** | 极强（需折腾插件） | 多走浏览器重采样 | 易被二次转码 |
| **DTS-WAV 爆音修复** | **自动魔数识别 + 软限幅防破音** | 需手动装 DTS 插件 | ❌ 播放“呲呲”白噪音 | ❌ 无法播放或白噪音 |
| **60fps 卡拉OK 桌面歌词** | **真无框纯透明 + 双色自由调色** | 需复杂配置 ESLyric | 多数有窗口框或无桌面词 | 带广告/灰歌限制 |
| **乱序命名 & 精准配词** | **一键洗标 + 毫秒时长对轴 + 直接编辑** | 需逐首手动搜词 | 支持有限 | 易错配封面与 Live 版词 |
| **上手门槛** | **开箱即用 · 6 套明暗皮肤 · 零广告** | 界面与插件学习成本高 | 一般 | 广告多、强绑定账号 |

---

## 🚀 快速下载（无需编译 · 开箱即用）

前往 [**GitHub Releases 页面**](https://github.com/liuccc6/RunYin/releases) 按需选择任意一种版本（均仅约 **6 MB**，完全免费无广告）：

| 版本类型 | 文件名 | 适用人群 | 数据保存位置 |
| :--- | :--- | :--- | :--- |
| **💿 Windows 标准安装版**（推荐） | `RunYin-v1.1.0-Windows-x64-Setup.exe` | 习惯下一步向导安装、自动创建开始菜单与桌面快捷方式、支持系统标准卸载 | `%APPDATA%\RunYin\`（覆盖升级不丢歌单与配置） |
| **🎒 Windows 绿色免安装版** | `RunYin-v1.1.0-Windows-x64-Portable.zip` | 喜欢解压即用、拷进 U 盘或移动硬盘随身携带曲库 | `RunYin.exe` 同级 `data\` 目录 |

> **音质小贴士**：常见 `FLAC / WAV / MP3 / M4A / OGG` 开箱即播无需任何额外组件；如需播放 `APE / DTS-WAV / DSD (DSF/DFF) / WavPack` 等发烧格式，请确保系统 `PATH` 中已安装 `ffmpeg`。

---

## 🖼️ 实机界面预览

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/main_dark.png" alt="润音无边框暗夜曜石主界面" />
      <br /><sub><b>暗夜曜石 · 无系统标题栏沉浸曲库（展示格式徽章与文件大小）</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/main_light.png" alt="润音纯白简约浅色主题" />
      <br /><sub><b>纯白简约 · 6 套明暗皮肤一键实时切换</b></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/fullscreen_karaoke.png" alt="60fps 卡拉OK 逐字进度双色全屏歌词" />
      <br /><sub><b>全屏沉浸歌词 · 60fps 卡拉OK 双色进度走字 & 毫秒偏移微调</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/settings_karaoke.png" alt="歌词双色预设与手动取色器实时预览" />
      <br /><sub><b>6 套双色预设 + 手动自定义播放前/后颜色（实时动画预览）</b></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/desktop_lyrics.png" alt="真无框纯透明桌面悬浮歌词" />
      <br /><sub><b>真无框透明桌面悬浮歌词 · 零窗框、可鼠标穿透锁定</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/sites_download.png" alt="外站净化找歌与实时下载管理" />
      <br /><sub><b>外站找歌净化窗口 · 自定义下载目录、实时进度、大小展示与一键删除</b></sub>
    </td>
  </tr>
</table>

---

## ✨ 核心功能详解

### 1. 真无损原生音频引擎（WASAPI 直通 · 16 种格式全吃）
- **Rust 原生 Symphonia + Windows WASAPI**：全程由 Rust 引擎解码输出至系统声卡，不经过浏览器重采样，支持在设置页实时热切换耳机 / 音箱 / 外接 DAC 解码器。
- **支持 16 种本地格式**：`FLAC`、`WAV`（含 24-bit / 32-bit / 64-bit Float）、**`DTS-WAV`**、`AC3-WAV`、`APE`、`DSD (DSF/DFF)`、`WavPack (WV)`、`TAK`、`TTA`、`AIFF/AIF`、`MP3`、`M4A`、`OGG`、`Opus`、`AAC`、`WMA`。
- **发烧级重采样 & 根治 DTS-WAV“呲呲”爆音**：
  - 同采样率（如 48kHz→48kHz）**逐采样无损直通**；跨采样率采用**跨包连续 4 点 Catmull-Rom Cubic Hermite 三次样条插值**；
  - 自动探测伪装成普通 PCM WAV 的 DTS-CD / DTS-ES 6.1 环绕流（`FF 1F 00 E8` 等同步头），自动标注 `DTS` 徽章并切入软限幅降混解码，彻底消除白噪音与削波破音。

### 2. 60fps 卡拉OK 双色进度歌词 + 完全无框桌面悬浮词
- **进度染色卡拉OK 模式**：播放前一个颜色、播放后随演唱进度 60fps 丝滑染色（也支持切回经典整句高亮）。
- **6 套高对比双色预设 + 手动自由调色**：珊瑚流光 / 晴空电音 / 翡翠清韵 / 黑胶鎏金 / 樱花甜粉 / 霓虹紫青，还可用取色器自由搭配任意双色，全屏歌词与桌面歌词实时同步。
- **真无框透明桌面歌词**：彻底去除窗框、阴影与悬停黑底，纯文字悬浮于桌面之上；支持调节字号、**鼠标穿透锁定**（托盘右键随时解锁）。
- **毫秒级时长精准配词**：多源（酷狗/QQ/网易云）并发搜词并按真实毫秒时长差（`Δ0.2s`）排序，支持 `±0.1s / ±0.5s` 实时偏移微调并写回本地 `.lrc`。

### 3. 通用复杂命名解析 · 一键体检 · 歌曲信息直接编辑
- **通用复杂命名解析**：无论硬盘里的老歌是 `01.周杰伦 - 晴天 [SQ无损]`、`12周杰伦 - 七里香`、`荷塘月色 - 凤凰传奇 (Live)` 还是带微信/Q群水印的杂乱文件名，自动清洗并双向联机反查纠正反转命名（同时智能保护 `2002年的第一场雪`、`500 Miles` 等数字歌名）。
- **一键补齐封面与标签**：原生支持读取/修复 APEv2 封面与 UTF-8 标签，补齐 600×600 高清内嵌封面与同目录 `.lrc`。
- **随时手动直接编辑**：右键任意歌曲（或在全屏歌词顶部）点击「**✎ 编辑歌曲信息 / 封面**」，直接修改歌名、歌手、专辑、更换本地封面，并可选同步重命名音频文件与同名 `.lrc`（自动迁移红心收藏与歌单，不中断收听体验）。

### 4. 外站净化下载管理 & 极简无边框体验
- **外站找歌净化窗口**：自由增删外站列表，软件内独立打开并自动拦截第三方广告弹窗。
- **可配置下载目录 + 实时进度 + 一键删歌**：支持自定义下载保存路径，下载时实时展示 **已下载/总大小 (MB)、百分比与网速 (MB/s)**，完成后自动洗标配词入库；曲库与下载列表均直观显示文件大小（支持按大小排序），一键定位或彻底删除本地音频与 `.lrc`。
- **极简无边框桌面体验**：去除生硬的 Windows 系统窗口标题栏，支持 **6 套明暗皮肤**、全局媒体快捷键（`Ctrl+Alt+Space` / `←` / `→` / `L`）与**关闭最小化到系统托盘**后台静默听歌。

---

## 🛠️ 从源码构建 & 打包安装程序

### 前置依赖
- **Rust 工具链**（1.80+，`x86_64-pc-windows-msvc`）与 Visual Studio C++ Build Tools
- **Microsoft Edge WebView2 Runtime**（Windows 11 默认内置）
- （可选）**Inno Setup 6**：用于编译 Windows 安装程序 `.exe`

```powershell
# 克隆仓库
git clone https://github.com/liuccc6/RunYin.git
cd RunYin

# 运行核心单元测试（复杂命名解析、DTS-WAV 魔数探测、三次样条重采样与软限幅）
cargo test

# 编译高性能发布版（产物位于 target\release\RunYin.exe）
cargo build --release

# （可选）打包 Windows 标准安装程序 RunYin-v1.1.0-Windows-x64-Setup.exe
Copy-Item target\release\RunYin.exe release\RunYin.exe -Force
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\RunYin.iss
```

> **中国大陆开发者加速提示**：若拉取 `crates.io` 依赖较慢，可在本地创建 `.cargo/config.toml`（已被 `.gitignore` 忽略）配置国内稀疏索引镜像（如 `rsproxy-sparse`）。

---

## 💬 联系作者与赞赏支持

润音 RunYin 由作者利用业余时间持续打磨，遵循 **MIT 协议永久免费开源**，无广告、无账号绑定、无隐私收集。

如果这款播放器帮你盘活了硬盘里的无损音乐、让你每天听歌更顺手，欢迎顺手给仓库点一颗 **⭐ Star**，也欢迎扫码交流反馈或请作者喝杯咖啡 ☕：

<div align="center">
<table>
  <tr>
    <td align="center" width="50%" style="padding:16px">
      <img src="docs/images/wechat_contact.jpg" width="220" alt="微信联系作者" />
      <br /><br />
      <b>💬 微信联系作者</b><br />
      <sub>Bug 反馈 · 新功能建议 · 本地无损曲库交流</sub>
    </td>
    <td align="center" width="50%" style="padding:16px">
      <img src="docs/images/wechat_reward.jpg" width="220" alt="川的赞赏码" />
      <br /><br />
      <b>☕ 请作者喝杯咖啡（川 的赞赏码）</b><br />
      <sub>您的每一份鼓励都是持续更新的动力</sub>
    </td>
  </tr>
</table>
</div>

---

## 📄 开源协议与免责声明

- 本项目基于 [MIT License](LICENSE) 开源。
- 「外站找歌」功能仅提供用户自主配置的网页净化浏览与本地文件整理工具，软件本身不托管、不提供任何受版权保护的音频内容。请支持正版音乐，仅将本软件用于个人合法本地音频收藏管理与学习交流。

---

<sub><b>相关关键词 / Search Keywords</b>：本地无损音乐播放器 · Windows 无损音乐播放器 · Rust 音乐播放器 · Tauri v2 Music Player · foobar2000 替代 · MusicPlayer2 替代 · FLAC 播放器 · WAV APE DTS DSD 无损解码 · DTS-WAV 爆音修复 · WASAPI 直通声卡 · 卡拉OK 逐字进度歌词 · 无边框透明桌面歌词 · LRC 歌词时长精准匹配 · 歌曲标签封面编辑器 · Windows Local Lossless Audiophile Audio Player</sub>

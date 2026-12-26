# Camera G · 本地相册

> 纯本地、零网络的照片与视频相册；按拍摄时间排成时间流，自带调色台与归档整理。
> Tauri 2 + Rust + 原生 ESM 前端（无 node 构建链）。

- **完全离线**：没有网络请求、没有遥测；EXIF 解析、缩略图、调色都在本机完成
- **非破坏性**：浏览与调色不改原图；整理执行可一键撤销，重名自动加 `-1`、`-2`
- **单文件安装**：MSI 安装后即用，不依赖 Rust / Node / Python 运行时
- **可移植数据**：`CAMERAG_DATA_DIR` 可把索引与缓存指到任意目录

当前版本 **0.2.0**，内部包标识 `com.photosorter.desktop`（保持与旧版一致，升级不丢数据）。

## 界面速览

![应用图标：黑色精装相册 + CG 烫金字母，256 至 16 px](docs/screens/p39-01-icon-sizes.png)

应用图标是一本黑色精装相册：深暖黑封面、黄铜细线框、象牙到金箔渐变的 **CG** 衬线字母、底部三层书页。
主稿 [src-tauri/icons/cg-album-master.png](src-tauri/icons/cg-album-master.png) 由
[tools/make-app-icon.py](tools/make-app-icon.py) 生成，可复现。

![相册时间流](docs/screens/p9-01-uniform-frames.png)

![编辑页](docs/screens/p36-01-editor-default.png)

![对比菜单](docs/screens/p36-02-compare-menu.png)

---

## 1. 功能

### 相册（时间流）

- 年 / 月 / 日三级分组：月头吸顶，月份内按天分小标题（日期 + 星期 + 当天数量）。
- 统一 **3:2 画框**：横图铺满、竖图居中留白（`object-fit: contain`），不再按原图比例改变画框。
- 留白处用**该照片自己的模糊放大底色**填充（环境底色），不再露出主题的白色底；宽图上下同理。
  是否显示按图片加载后的真实宽高比（EXIF 方向已校正）判断，不依赖索引里的宽高。
- 右缘年份索引：点年份直接筛选到那一年（再点一次或点「全部」返回），不依赖已加载分页。
- 筛选：全部 / 照片 / 视频 / RAW / 收藏 / 全景（含年份筛选标签）；文件名 / 相机 / 月份搜索；
  密度 密/中/疏。**不再按设备生成「相机 / 大疆 / Apple」等标签页**——设备只取数量前 3 既不完整又占位置，
  设备信息保留在查看器信息栏与搜索里。切筛选 / 搜索后回到第一屏；筛选标签可换行，窄窗不会被横向裁掉。
- 多选：`Ctrl` 加选、`Shift` 区间选；底部操作条支持收藏、加入相册、定位文件。
- 编辑过的照片在网格里显示调色后的缩略图（不再有 EDIT 角标）。

### 查看器

- 双击打开，`←/→` 切换、`Esc` 关闭、滚轮缩放（1–6×）、放大后拖拽平移、双击切 1×/2.5×。
- **从资源管理器直接打开图片**：安装 MSI 后，右键图片 →「打开方式」里会出现 Camera G，
  也可以在 Windows 默认应用里把它设为 JPG / PNG / GIF / WebP / BMP / TIFF / HEIC / AVIF / RAW 的默认程序。
- **所在目录没导入相册也能打开**：双击图片会直接把对应文件显示在查看器里（`单张` 模式：无胶片条 / 上一张下一张，
  不出现在相册时间流里，不移动、不改写文件，也不会添加它的文件夹）。Esc 关闭后回到相册；
  之后若导入该文件夹，同一文件会变成正常库内条目，再打开时恢复胶片条与相邻图片。
- 应用已在运行时再次双击别的图片：复用同一个窗口切换到新图（单实例），不会开第二个进程；
  已在索引里的图片走正常查看器，未导入的走单张模式。路径可含空格 / 中文；非图片文件会给出「暂不支持打开这种文件」提示。
- 「上一张 / 下一张」是贴在画面左右两侧的箭头按钮，**只在鼠标移到画面上时出现**，移到信息栏或胶片条即隐藏；
  竖图放在两侧留白里，横图叠在画面内侧，放大 / 平移后跟着可见画面走；到头的那一侧变淡且不可点。
- 图像为 **2560 px 预览**；有编辑时显示调色版，与原图对比一致。
- 右侧信息栏：拍摄时间、相机、格式/像素、大小、设备、时间来源、路径；
  **默认显示** RGB + 亮度直方图，悬停读 0–255 亮度与各通道计数。
- 打开时先用缓存里的缩略图占位，2560 预览加载完成后替换；相邻图片与悬停的瓦片会预取 2560 预览。
  2560 预览走缩略图管线（JPEG 缩放解码 + 缓存），比整张解码快得多。
- 竖图两侧留白同样使用该照片的模糊色（环境底色），胶片条里的竖图缩略图也一样。
- 底部胶片条：**鼠标滚轮可一直横向翻看整个筛选结果**（竖滚轮直接当横向滚动用），不限于相册已加载的前 200 张；
  滚到想看的照片点选即可，选中后胶片条保持位置并把当前项描边，用键盘 / 箭头切到可视区外时会自动居中。
  胶片条是虚拟列表：只渲染视口附近的十几张缩略图，数据按 80 张一块从后端取（`assets_window`），
  230 张实测从第 2 张一路滚到第 230 张没有断层；横竖图缩略图都完整显示并带各自的模糊底色。
- 视频播放时右上出现「截取画面」：按当前播放位置截一帧，保存为 `视频名_frame_02s.jpg`
  （同目录，重名加后缀），并自动入库；图片不显示该按钮。

### 相册集

- 新建 / 删除相册；把选中项加入相册或移除；封面按素材类型自动挑选。

### 导入（独立页签）

- 一次添加**多个文件夹**，列表显示「已入库 N 项 / 待导入」。
- 「开始导入」逐个扫描，只读元数据，不改动、不移动文件；完成后相册立即可见。
- 移除已入库目录只删索引（会确认），磁盘文件不受影响。
- 与整理台的源目录完全独立，各自记住自己的路径。

### 整理台（四步）

1. **源目录**：源文件夹 + 目标根目录，递归扫描并生成预览入口（扫描会更新相册索引）。
2. **策略**：规则增删、启停、拖动排序；匹配任意 / 扩展名 / 文件名包含 / 前缀 / 相机；
   路径模板、TOML 导入导出与直接编辑。
3. **计划**：操作模式（移动 / 复制 / 硬链接）+ 干跑对照表与统计，重名自动加后缀
   （目标根目录在第一步设置）。
4. **执行**：执行前确认撤销日志可写；执行时二次校验目标，绝不覆盖；可一键撤销上一批。

### 图片编辑

- 20 个参数化预设（Leica 4 / Hasselblad 3 / DJI 3 / 网红风格 10），强度 0–100%，缩略图实时渲染。
  参数参照公开调色资料重标定（Fujifilm Classic Chrome、Portra 400、日系、青橙、赛博、港风等）；
  点击预设只切换选中态与主画布，不重建面板，缩略图不会闪烁。
- 参数：曝光/对比/高光/阴影/白/黑/亮度；饱和度/自然饱和度/色温/色调/色相；分离色调；
  4 通道多点曲线；8 色相 HSL；去雾/清晰度/锐化/降噪/颗粒/暗角/光晕。
  「黑色 / 暗角」方向与 Lightroom 一致：负数压暗、正数提亮。
- 几何：裁剪（自由 + 1:1 / 4:3 / 16:9 / 3:2 / 9:16）、90° 旋转、水平/垂直翻转、
  任意角、水平/垂直透视。裁剪框有 8 个把手，操作条固定在画布底部。
- 对比：**按住图片看原图**，松开即回到调整后（鼠标 / 触屏均可，键盘按住 `\`），不需要先勾选或切模式。
   左侧「对比」打开菜单：仅看调整后（`Esc`）/ 左右并排（`Y`）/ 上下并排（`Alt+Y`）/ 滑动分割线（`Shift+Y`）；
   并排是两张完整画面，分割线可拖动或聚焦后用方向键 / Home / End 微调，`Esc` 先退出对比再关闭编辑页。
   另有历史回滚（最多 80 步）。
- **非破坏性**：编辑只保存参数（SQLite `asset_edit`），原图不改；「导出副本」按参数渲染全分辨率并入库。
- **退出确认**：有改动时返回会询问「保存… / 不保存 / 取消」；保存会弹目录选择并导出副本，
  不保存则恢复打开时的状态。
- 所有滑杆拖动实时生效，数值只做回显；双击整行归零。

### 设置

- 四套主题：展厅（深色）、暖石、桉树、茶纸；只换颜色/字体/圆角，功能不变。
- 「默认图片查看器」：说明已注册的图片类型与打开方式，一键「打开 Windows 默认应用设置」。
- 相册库根列表与移除；缩略图缓存统计与清理；数据目录/索引/策略路径；版本信息。

---

## 2. 安装

下载 `Camera G_0.2.0_x64_zh-CN.msi` 双击安装：

- 应用名 / 开始菜单 / 桌面快捷方式均为 **Camera G**，装到 `%ProgramFiles%\Camera G`；
- 安装会注册图片「打开方式」候选：`JPG / PNG / GIF / WebP / BMP / TIFF / HEIC / AVIF / RAW`（20 种扩展名）。
  不会改写你现有的默认图片程序；要用 Camera G 默认打开，请在 Windows 设置 → 默认应用里选择它（设置页有快捷按钮）。
- per-machine 安装，需要管理员权限；
- 安装包未签名，Windows 可能提示 SmartScreen，选择「更多信息 → 仍要运行」。

---

## 3. 从源码构建

依赖：Rust 1.77+；Windows 需要 WebView2 Runtime 与 MSVC Build Tools。
前端是纯静态 ESM，**不需要 node / pnpm**。

```bash
cd src-tauri
cargo build --release              # 只出二进制 target/release/Camera G.exe
cargo tauri build --bundles msi    # 出 MSI 安装包
cargo tauri build                  # 出 exe + MSI + NSIS
cargo test                         # 132 项单元 / 集成测试
```

产物：

```
src-tauri/target/release/Camera G.exe
src-tauri/target/release/bundle/msi/Camera G_0.2.0_x64_zh-CN.msi
src-tauri/target/release/bundle/nsis/Camera G_0.2.0_x64-setup.exe
```

---

## 4. 数据与隐私

默认数据目录：`%APPDATA%\com.photosorter.desktop`

| 文件 / 目录 | 内容 |
| :--- | :--- |
| `catalog.db` | SQLite 索引（WAL）：库根、资产、相册、编辑参数 |
| `settings.json` | 上次源/目标目录、递归、缩略图开关、导入列表、主题 |
| `undo_log.json` | 整理撤销日志（按批次） |
| `thumbs/` | 缩略图缓存（320 / 640 / 1600 三档） |
| `edits/` | 编辑预览与调色缩略图缓存（按 `id + mtime + hash`） |

- 应用不访问网络、不收集使用数据；删除数据目录即可完全清除。
- `CAMERAG_DATA_DIR` 可覆盖数据目录（便携模式 / 测试）。
- `CAMERAG_FFMPEG` 可指定 ffmpeg（可选，用于视频首帧）。

---

## 5. 格式与限制

| 类型 | 说明 |
| :--- | :--- |
| 图片 | JPEG / PNG / WebP / GIF / BMP 原生解码；HEIC / HEIF 与部分 RAW 依赖系统解码器或内嵌预览 |
| 视频 | MP4 / MOV 由 WebView2 播放；首帧优先系统缩略图，装 ffmpeg 更稳；播放中可「截取画面」存为图片 |
| 编辑导出 | 支持 `image` 可解码的格式（JPEG/PNG/WebP/GIF/BMP）；HEIC / RAW 可浏览，导出会提示格式不支持 |
| 全景 / INSV | 无通用预览时显示占位卡片，可交给系统程序打开 |
| 删除 | 本轮不提供删除；相册只读，删除请走资源管理器 |

字体方面，设计稿使用 Cormorant / Fraunces / Lora 等 OFL 字体，安装包**不自带字体文件**，
会回退到 Georgia / Segoe UI / Consolas；把字体装进系统即可自动生效。

---

## 6. 技术架构

```
Tauri 2 (Rust)                         WebView2 (原生 ESM)
├─ scanner      扫描 / 入库            ├─ views/        相册 / 查看器 / 相册集 / 导入 / 整理台 / 编辑 / 设置
├─ catalog      SQLite v2              ├─ data/         分页、布局、缩略图 URL
├─ metadata     EXIF / 视频 / XMP      ├─ editor/       WebGL2 预览、曲线、直方图、预设
├─ thumbs       五级缩略图管线         ├─ ui/           瓦片、HUD、对话框、Toast
├─ policy       规则匹配与模板         └─ core/         IPC、路由、状态、主题
├─ organizer    执行 / 撤销（undo_log.json）
├─ executor     文件操作（移动/复制/硬链接）
├─ edit         参数模型 / CPU 渲染 / 导出
└─ protocol     thumb:// media://
```

**索引（SQLite schema v2）**：`meta / root / asset / album / album_item / sidecar / asset_edit`，
`asset` 上带 `fingerprint / taken_at / flags / stack_id / edit_hash / edited` 等字段。

**协议**

- `thumb://<id>?w=320|640|1600[&e=<hash>]`：缩略图；带 `e` 时出调色后的版本。
- `thumb://<id>?w=2560&raw=1`：查看器 / 编辑器用的 2560 原图预览（走缩略图管线，缓存 `thumbs/<指纹>_2560.jpg`）。
- `media://<id>`：原文件，支持 HTTP Range（206，16 MB 分块），供视频播放。

**缩略图管线（按优先级）**

1. 原生解码（JPEG 走 1/8–1/2 缩放解码）；
2. 内嵌预览（RAW / HEIC 的预览图）；
3. Windows `IShellItemImageFactory`（3 秒超时）；
4. 外部 ffmpeg 抽帧（可选）；
5. 占位卡片（扩展名 + 设备 + 外部打开）。

并发 3 路；解码上限 320 MB / 20000 px；生成永远在阻塞线程池，不占 UI 线程。

**编辑管线**：预览在 WebGL2（几何 → 1/4 低频层 → 调色），导出在 Rust 用同一套公式
（几何 → 低频层 → 调色 → 编码）。参数 JSON 是前后端唯一契约，保存到 `asset_edit`。

**命令分组（节选）**：扫描与索引（`scan_folder / timeline_index / assets_page / assets_window / asset_detail /
asset_neighbors`）、库根（`library_roots / library_add_root / library_remove_root`）、
相册（`albums_list / album_create / album_add / album_remove …`）、整理
（`preview_library / preview_sort / execute_sort / undo_last / list_undo_batches`）、
设置与缓存（`get_settings / save_settings / thumb_stats / thumb_gc / clear_cache`）、
资源管理器打开（`open_file_path / take_open_requests / open_default_apps_settings`）、
编辑（`edit_get / edit_save / edit_reset / edit_export`）。

---

## 7. 目录结构

```
.
├── dist/                     # 前端（直接嵌入二进制）
│   ├── index.html            # HUD 骨架 + 查看器 + 编辑器 + 对话框
│   ├── styles/               # tokens / themes / base / hud / panels / gallery / viewer / desk / editor
│   └── js/
│       ├── core/             # api / dom / emitter / format / router / store / theme
│       ├── data/             # library（分页）/ layout（时间流布局）/ thumbs（URL）
│       ├── editor/           # gl（WebGL2）/ params / presets / curves / histogram
│       ├── ui/               # tile / hud / loader / toast / dialog / prompt / digits
│       ├── views/            # gallery / viewer / albums / import / desk / editor / settings
│       └── main.js
├── src-tauri/                # Rust 后端与 Tauri 配置
│   ├── src/                  # scanner / catalog / metadata / thumbs / policy / organizer / edit …
│   ├── tauri.conf.json       # productName = Camera G, identifier = com.photosorter.desktop
│   └── icons/
├── tools/                    # 预览服务器、mock 数据、CDP 诊断（不打包）
├── docs/                     # 重构计划、界面截图
├── legacy/                   # 重构前的 app.js / style.css（仅留档）
├── rules.toml                # 默认整理策略
└── 样式表*.txt               # 四套主题的设计来源
```

---

## 8. 性能（release 实测）

| 场景 | 结果 |
| :--- | :--- |
| 写入 20 000 条索引 | 173 ms |
| 20 000 条分桶 + 首页查询 | 40 ms |
| 20 000 条全量取回 | 27 ms |
| 24 MP JPEG → 320 px 缩略图 | 48 ms |
| 查看器上一张/下一张（20 000 条） | 20 ms |
| 编辑预览 2560 px（首次 / 缓存） | 约 200 ms / < 40 ms |
| 导出 24 MP（几何 + 调色 + JPEG） | 约 0.8–1.5 s |

前端加载：缩略图按 DPR 请求（320/640）、`decoding="async"`、滚动预取下一屏 12 张、
查看器预取相邻两张、预设缩略图按「图片 + 几何」缓存、滑杆拖动 rAF 合帧。

---

## 9. 开发与界面预览

不需要编译 Rust 也能看界面（注入 mock 数据）：

```bash
node tools/serve-preview.mjs     # http://127.0.0.1:4173/preview
```

支持的 query：`view=` 视图、`step=` 整理台步骤、`seed=1` 生成整理计划、`open=1` 打开查看器、
`edit=1` 进入编辑页、`select=1` 演示多选、`year=2023` 年份筛选、`theme=stone` 切主题、
`scroll=1500` 滚动位置、`perf=1` 显示性能覆盖层、`click=<id>` 点击指定按钮。

真实应用诊断（WebView2 远程调试）：

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
& ".\src-tauri\target\release\Camera G.exe"
node tools/cdp.mjs eval "document.title"
node tools/cdp.mjs shot out.png
node tools/cdp.mjs console 2000
```

---

## 10. 文档

- [docs/相册重构计划.md](docs/相册重构计划.md)：架构取舍、P0–P5 记录、性能修复、编辑与主题实施。
- [docs/screens/](docs/screens)：各阶段真实界面截图。

第三方依赖：Rust 依赖见 `src-tauri/Cargo.lock`；界面字体为设计稿的 OFL 字体，安装包不含字体文件。

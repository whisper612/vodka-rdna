# vodka-rdna

[![Discord](https://img.shields.io/badge/Discord-加入-5865F2?logo=discord&logoColor=white)](https://discord.gg/UbvZsSkxz)
[![QQ 群](https://img.shields.io/badge/QQ%20群-1137057759-12B7F5?logo=tencentqq&logoColor=white)](#社区)

[English](README.md) · **简体中文**

让 [VODKA](https://github.com/skuza-oss/vodka) 能在 **AMD Radeon 显卡**上运行的分支。VODKA 是 skuza 基于 `larp`（Xbox Series 兼容层）做的高性能分支，只支持 NVIDIA：在 AMD 显卡上编译着色器时会崩溃。本分支修复了这个问题。它用**你自己的游戏副本**，在 Windows PC 上运行这款游戏的 Xbox Series 版本。

> **本仓库不包含任何游戏文件、游戏代码、游戏素材、存档、缓存或专有 SDK 文件。** 你需要自己的游戏副本。本项目与游戏的开发商和发行商无关，也与 VODKA 的作者无关。

## 当前状态

**早期版本，只在一张显卡上测试过。** 在 RX 7900 XTX（RDNA 3）上，游戏可以启动、编译完全部着色器、进入游戏世界并正确渲染，连续运行 7 分钟没有出错。

- 没有在其他显卡上测试。RX 6000 和 RX 9000 系列可能还需要更多修复。
- 第一次启动时，世界刚出现、管线还在编译的那一刻，出现过一次显卡驱动重置（`0x887A0006`）。之后的启动都正常。如果你遇到，重新启动即可。
- 发布包含 VODKA 的启动器（`vodka-launcher.exe`，只从本分支的发布页更新），也可以用 `play.ps1` 从命令行启动：见[快速开始](#快速开始)。
- 基于 VODKA v0.6.1。

## 快速开始

> **首次启动要开哪些性能选项？** 先用默认设置。使用启动器时，无需额外设置 `LARP_*` 性能调优变量。选好分辨率和帧率上限，再按 **F10** 设置 FSR。如果能稳定复现卡顿，每次只改一个可选设置，重启后在同一场景对比。

1. **下载**：在[发布页](https://github.com/VGLALALA/vodka-rdna/releases)下载最新的 `vodka-rdna-win64.zip`，解压到一个单独的文件夹，不要放进游戏文件夹。想校验下载，可以把 `Get-FileHash -Algorithm SHA256 .\vodka-rdna-win64.zip` 的结果和同一发布里的 `SHA256SUMS.txt` 对比。
2. **更新 AMD 显卡驱动**（Adrenalin），如果驱动比较旧。
3. **运行 `vodka-launcher.exe`**，选择游戏文件夹，让它下载运行时，然后点击 **Play**。请用 FSR，不要选 DLSS。或者用命令行：**在解压出的文件夹里打开 PowerShell**（按住 Shift 右键点击文件夹，选"在此处打开 PowerShell 窗口"），运行下面的命令，把路径换成你自己的游戏文件夹：

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\play.ps1 -Game 'D:\Games\YourGameFolder'
   ```

   游戏文件夹就是包含 `MicrosoftGame.config` 及其所指 exe 的那个文件夹。路径会被记住，以后只需运行 `.\play.ps1`。
4. **第一次启动**
   - 脚本会从 [VODKA 自己的 v0.6.1 发布](https://github.com/skuza-oss/vodka/releases/tag/v0.6.1) 下载 VODKA 的替换着色器，并从微软和 AMD 官方下载 Direct3D 12 运行时和 AMD FidelityFX（`get-runtimes.ps1`，每个文件都会核对固定的 SHA-256；启动器的“运行库”页面也一样）。本仓库和它的发布包里不含任何着色器。
   - 然后游戏窗口打开，在开始界面编译着色器和管线。在 Ryzen 7 9800X3D 上大约 10 分钟，最长可能 25 分钟。在开始界面按 A（或回车）；编译完成后游戏会继续。
   - 如果第一次启动时游戏自己关闭了，再运行一次 `play.ps1`。已经编译好的内容会保留，之后启动不到一分钟。

**`play.ps1` 的选项：**

| 选项 | 含义 |
| --- | --- |
| `-Console series-s` | Series S 模式：占用显存更少，适合 8 GB 显卡。默认 `series-x`。 |
| `-Resolution 2560x1440` | 输出分辨率。默认用游戏自己的（Series X 为 4K）。 |
| `-FrameRate 60` | 帧率上限。默认 60。 |

超分辨率、帧生成等设置在游戏内 **F10** 菜单和 `settings.ini` 里。AMD 显卡请用 FSR；DLSS 相关选项需要 NVIDIA 显卡。启动器和 `play.ps1` 共用同一个位置：存档和设置在 `%APPDATA%\app.vglalala.vodka-rdna\data`（如果游戏 exe 旁边有 `data` 文件夹，则用那个），缓存在 `%APPDATA%\app.vglalala.vodka-rdna\cache`。

直接运行 `vodka.exe` 时，可用 `.\vodka.exe config` 查看实际路径。用 `LARP_DATA_DIR` 指定存档和设置目录，用 `LARP_CACHE_DIR` 指定缓存目录。请将两者分开放在源码目录之外，以免清理缓存时误删存档。将 `LARP_FSR_PATH` 指向包含 `amd_fidelityfx_loader_dx12.dll` 的文件夹，用 `LARP_RESOLUTION` 指定输出分辨率，例如 `2560x1440`。

**遇到问题**：请到 [Issues](https://github.com/VGLALALA/vodka-rdna/issues) 反馈，附上显卡型号、驱动版本和该 `data` 文件夹里游戏目录下的 `crashes.log`。

### Smooth Criminal（可选性能预设）

要一起试用上传、纹理和帧调度优化，启动前只需设置**一个**环境变量。使用 PowerShell 时，请在设置后从同一窗口启动运行器。

```powershell
$env:LARP_PERF_PROFILE = 'smooth-criminal'
```

也可以用简称 `smooth`。预设仅为未单独设置的变量提供以下默认值。

| 功能 | 除特别注明外，以下变量均设为 `1` |
| --- | --- |
| 上传池 | `LARP_UPLOAD_PREWARM`、`LARP_UPLOAD_ADAPTIVE`、`LARP_UPLOAD_CHUNKED`、`LARP_UPLOAD_EXACT_MAX`、`LARP_UPLOAD_LARGE_RETAIN` |
| 减少锁竞争与归还描述符槽位 | `LARP_FIRST_SEND_RETRY`、`LARP_SLOT_PACE` |
| 纹理 | `LARP_MIP_EARLY`、`LARP_MIP_BURST`、`LARP_MIP_REUSE`、`LARP_MIP_TAIL` |
| 缓冲区查找 | `LARP_MIP_BUFFER_MEMO` 在仅发布纹理 mip 的情况下保留同一帧内的缓冲区查找结果。设为 `0` 可恢复每次变更后重新查找的行为。 |
| 帧呈现 | 在支持的手动 FSR 2× 路径上使用 `LARP_FG_PACING=adaptive` |

**本分支还提供以下默认值**，预设的两种名称均适用。

| 功能 | 默认值 | 效果 |
| --- | --- | --- |
| 输出 | `LARP_RESOLUTION=2560x1440` | 优先使用 1440p，覆盖已保存的分辨率。需要 1080p 时可设为 `LARP_RESOLUTION=1920x1080`。 |
| 超分辨率 | `LARP_DEFER_UPSCALER_RESET=1` | 在 F10 中更改超分辨率或渲染比例后，下次启动时生效。设为 `0` 可立即生效。 |
| 帧生成 | `LARP_FSR_FG_PROXY=0`、`LARP_FG_PAUSE_SPEED=0` | 使用手动 FSR 呈现路径，停用按速度暂停帧生成的功能。车辆拖影可能更明显。 |
| 纹理 | `LARP_KEPT_MIPS_MB=768` | 最多保留 768 MiB 的纹理 mip。显存紧张时可调低。 |
| 上传内存 | `LARP_HEAP_GROW_ONE=1`、`LARP_UPLOAD_HEAP_RETAIN=1` | 延用现有的堆扩容和有限上传堆预留设置。 |
| 磁盘缓存 | `LARP_CACHE_PACK=0` | 将着色器和管线缓存分文件保存。 |

请根据各自的安装位置设置 `LARP_DATA_DIR`、`LARP_CACHE_DIR` 和 `LARP_FSR_PATH`。帧率上限、超分辨率质量和帧生成开关仍可独立设置。原有的设备和内存检查仍然有效。代理路径不使用自适应帧调度。

**单独设置的变量优先。** 例如，另设 `$env:LARP_MIP_TAIL = '0'` 可单独关闭纹理层级借用，设 `$env:LARP_FG_PACING = 'default'` 可保留原有调度方式。使用此预设时，即使开启自适应补充，也能用 `LARP_UPLOAD_PREWARM=0` 关闭启动预热。删除单项设置后，该项恢复为预设值。

要恢复单独配置，请从启动器中删除 `LARP_PERF_PROFILE`，或在同一 PowerShell 窗口运行 `Remove-Item Env:LARP_PERF_PROFILE -ErrorAction SilentlyContinue`。修改后请重启运行器。未设置预设或预设名无法识别时，沿用原有默认值和单项设置。

### 本分支的管线预热

启用 `LARP_PERF_PROFILE=smooth-criminal` 后，冷启动期间可在驱动创建管线的同时，由其他 CPU 线程准备描述、翻译着色器和读取缓存。在 AMD 显卡上，缓存加载、重试和编译共用原来的并发上限。自动设置下，最多有 8 个工作线程同时调用驱动，内存较少时上限会更低。可扩展线程池时，同步请求也受此限制，且优先于后台任务。启动日志会分别列出工作线程数和驱动并发上限。

其他显卡在预热清单有效且物理内存和系统提交额度充足时，可临时扩展到逻辑处理器数（最多 24 个线程）。进入渲染阶段、启动结束或第 9 次需要无缓存编译时，预热专用线程退出。通过 `LARP_PIPELINE_WORKERS`、`LARP_PRELOAD_THREADS` 或 `LARP_PRELOAD_CPU` 手动指定线程数会禁用自动扩展。建议 AMD 用户保留自动设置。游戏中的线程策略保持不变。

### 本分支的便携版着色器

便携版在 [VODKA v0.6.1 基础包](https://github.com/skuza-oss/vodka/tree/v0.6.1/shaders/replace) 上替换了 [v0.8.0 的 13 个光线查询着色器](https://github.com/skuza-oss/vodka/commit/d6710c42a09ebe1fba92c8f5bb28f292d2231cac)。文件哈希记录在 `scripts/shader-pack.sha256` 和 `scripts/shader-dxr-v080.sha256` 中。通过 Americas Portable 更新运行器即可一并获取，首次启动可能需要重建管线。单独运行依赖下载脚本仍会使用原基础包。

### 基础帧率与帧调度

基础帧率上限在帧生成之前生效。例如，启动前设置 `$env:LARP_FRAME_RATE = '45'`。显式指定的 `play.ps1 -FrameRate` 参数优先。F10 菜单可选 20–60 FPS，步长为 5。临时覆盖结束后仍保留所选上限。选择游戏自身的帧率即可清除上限。

`LARP_EVEN_PACING` 默认开启，用于均匀安排每帧的开始时间。设为 `0` 可关闭，帧率上限仍生效。原有的手动 FSR 调度器还可通过 `LARP_FG_PACE_MADE=1` 在安排原始帧前等待首个生成帧的 GPU 信号，这可能增加延迟，默认关闭。

使用手动 FSR 帧生成时，`LARP_FG_PAUSE_SPEED` 指定暂停生成的相机速度阈值，未启用预设时默认为 10 米/秒。速度连续 30 帧低于阈值的 70% 后恢复。设为 `0` 或 `off` 可在高速移动时继续生成帧，但车尾拖影可能更明显。此选项独立于帧率上限。

未启用预设时，在 AMD 显卡上默认请求使用 FSR 交换链代理。设为 `LARP_FSR_FG_PROXY=0` 可使用下文的手动路径。可用 `LARP_FSR_FG_VERSION=3.1` 选择首个匹配的帧生成版本，删除变量或设为 `default` 可恢复自动选择。该选项不会自动开启帧生成，实际版本以启动日志为准。

如果在 F10 中切换超分辨率或渲染比例会导致设备重置，可在启动前设置 `LARP_DEFER_UPSCALER_RESET=1`。F10 会保存选项并在下次启动时应用。设为 0 可恢复即时切换。

### 手动 FSR 2× 帧生成的自适应帧调度（实验性）

在启动前设置以下环境变量，重启游戏后选择 FSR 2× 帧生成。

```powershell
$env:LARP_FSR_FG_PROXY = '0'
$env:LARP_FG_PACING = 'adaptive'
```

此模式使用独立的 DXGI 队列写入后缓冲区并提交画面，根据生成帧在 GPU 上完成的时间估算帧间隔，再延迟约半个间隔显示原始帧。最多保留一帧等待显示，可能影响延迟。建议用 PresentMon 对比相同场景下的实际显示间隔。

此模式要求使用原生交换链，关闭 AMD 代理、XeSS 帧生成和 Streamline。在手动 FSR 2× 模式下，它优先于 `LARP_FG_PACE_MADE`。关闭代理可能改变 FSR 版本，对比测试时请保持代理和版本设置一致。将 `LARP_FG_PACING` 设为 `default`，然后重启游戏，即可恢复原有调度方式。

创建交换链时会选定队列。进入菜单或在游戏内关闭帧生成后，后缓冲区仍由该队列写入。要恢复原有队列，请切换到默认调度模式并重启游戏。

### 缓冲区上传与启动时的内存预留

请在启动运行器前设置环境变量，每次修改后重启运行器。未使用预设时，下表中的开关默认关闭。设为 `1` 开启，设为 `0` 关闭。预热与自适应补充之间的关系见下表。

| 环境变量 | 作用 |
| --- | --- |
| `LARP_FIRST_SEND_RETRY` | 首次上传缓冲区时，若队列繁忙，先释放缓冲区表的锁，等待后重新查找条目。重试两次后按原有加锁顺序等待。此选项与内存堆设置相互独立。 |
| `LARP_UPLOAD_PREWARM` | 在启动阶段准备管线时，如果内存充足，后台线程最多可额外创建 7 个上传堆。启动时多用一些内存，有助于减少游戏过程中的分配。 |
| `LARP_UPLOAD_ADAPTIVE` | 根据近期需求和连续空闲区间的大小补充上传池。未使用 Smooth Criminal 时，开启后即使设了 `LARP_UPLOAD_PREWARM=0` 也会预热。 |
| `LARP_UPLOAD_CHUNKED` | 开启自适应补充后，后台每次以 32 MiB 为单位预分配空间。 |
| `LARP_UPLOAD_EXACT_MAX` | 开启自适应补充后，若启动阶段结束后有一个 32 MiB 的请求无法从池中满足，则仅扩容 32 MiB。较小请求仍沿用原有策略。 |
| `LARP_UPLOAD_LARGE_RETAIN` | 开启自适应补充后，优先释放较小的空闲堆。内存充足时保留两个大型备用堆，在预热期间或突发需求后的 30 秒内可保留第三个。内存紧张时仍可释放。 |

预热和自适应补充依赖两个默认开启的策略。`LARP_HEAP_GROW_ONE` 让同类内存堆逐个创建，并允许后台扩容。`LARP_UPLOAD_HEAP_RETAIN` 保留有限数量的空闲上传堆。将其中任意一个设为 `0` 都会同时关闭预热和自适应补充。要单独测试预热，可在关闭自适应补充的前提下，在新的 PowerShell 会话中只设置 `$env:LARP_UPLOAD_PREWARM = '1'`。未使用预设时，要跳过预热，请同时关闭预热和自适应补充。

## 社区

- Discord：[discord.gg/UbvZsSkxz](https://discord.gg/UbvZsSkxz)
- QQ 群：**1137057759**

## AMD 上的性能

测试平台：RX 7900 XTX，Ryzen 7 9800X3D，32 GB 内存。设置：Series X，输出 1920×1080，未设置超分，光线追踪开，60 帧上限，帧生成关，缓存已预热。每轮在开场场景中测 120 秒（镜头持续转动），之前先稳定 30 秒，记录每一帧的时间（`LARP_FRAMETIMES`）。测试日期 2026-12-11。

| 轮次 | 平均帧率 | 1% 低帧 | 0.1% 低帧 | 最长一帧 |
| --- | ---: | ---: | ---: | ---: |
| 1 | 41.1 | 36.5 | 34.9 | 29.0 毫秒 |
| 2 | 41.1 | 36.3 | 34.2 | 29.8 毫秒 |
| 3 | 42.5 | 37.7 | 36.1 | 28.8 毫秒 |
| **平均** | **41.6** | **36.9** | **35.1** | |

三轮中没有任何一帧超过 30 毫秒。这些数据不能和 VODKA 自己的 NVIDIA 数据或其他分支公布的数据直接比较：显卡、场景和设置都不同。

### 保留频繁复用的纹理层级

启动前设置 `LARP_MIP_REUSE=1`，可在同一淘汰优先级内优先保留近期复用过的 mip 层级集合。运行器最多记录 32,768 个近期淘汰的键，复用窗口为 120 帧。受保护的集合最多占用现有纹理保留预算的一半，必要时仍可淘汰。设为 `0` 后重启即可恢复默认顺序。

`LARP_KEPT_MIPS_MB` 可手动指定保留纹理的容量上限，单位为 MiB。未启用预设时默认取显存目标值的 1/24，限制在 128–512 MiB 之间。设为 `0` 后不再保留闲置的 mip 集合。调高上限可能减少重复加载，也会占用更多显存。另一个开关 `LARP_CACHE_PACK` 控制着色器和管线缓存的磁盘存储方式，未启用预设时默认打包，设为 `0` 后分文件保存。

## AMD 上原来的问题和我们的改动

VODKA 从不检查显卡是不是 AMD，所以 larp 的 AMD 版本里那些兼容措施它都没有；而且它自己的一处改动会让 AMD 驱动崩溃。

- **着色器编译崩溃**（`amdxc64.dll+0xe8f875`，每次启动都会发生）。VODKA v0.4.7 让每个已加载视图的尺寸查询都使用单独的句柄，AMD 的编译器在这样生成的三个光线追踪解析着色器上崩溃。现在只有缓冲区的尺寸查询使用单独句柄，和 larp 的做法一致。
- **AMD 兼容措施，检测到 AMD 显卡时自动开启**（来自 larp 的 AMD 版本）：
  - 光线追踪结构构建器的原子操作前加内存栅栏（`LARP_BVH_FENCES`）；
  - 像素着色器里的统一描述符索引从第一条 lane 读取（`LARP_HEAP_FIRST_LANE`）；
  - 跨组屏障的 UAV 设为全局一致（`LARP_COHERENT_VIEWS`）；
  - 被丢弃的像素在丢弃处直接退出（`LARP_NO_LIVE_QUADS`）；
  - 在此基础上，所有像素都越过丢弃继续执行，被丢弃的像素在最后才丢弃，天空下的树叶不再有阶梯状描边（`LARP_KILLS_GO_ON`，larp #3535；RX 6000 显卡上默认关闭，设为 `all` 可开启；也可以填着色器哈希列表）；
  - 位域和宽乘法改用普通整数运算（`LARP_PLAIN_INTS`）；
  - 无法按 64 lane 翻译的程序改用 32 lane 的形式；
  - 管线编译线程最多 8 个，并跳过可破碎玻璃的预处理着色器（`LARP_AMD_GLASS_PREPASS=1` 可恢复）。

  每个开关都可以设为 `0` 或 `1`；在 NVIDIA 显卡上它们不改变任何行为。
- **视图堆固定为 1,000,000 个视图**（`LARP_UNCAPPED_VIEWS=1` 使用更大的堆）。替换着色器里写死了这个堆的槽位；larp 的 AMD 版本发现，AMD 上用更大的堆时游戏世界会全黑。
- **分批归还描述符槽位**（可选）。启动前设置 `LARP_SLOT_PACE=1`，每批最多归还 64 个符合条件的槽位。常规调用每帧共用 2 毫秒的软预算。单次回调就可能超出预算。如果帧计数停止，预算耗尽至少 50 毫秒后，下一次符合条件的调用可获得新预算。此机制不会跳过帧标记或 GPU 完成检查。队列达到 32,768 个槽位或最早的槽位已等待 5 帧时，后续调用可处理额外批次。分批归还可能使纹理保留更久。设为 `0` 后重启即可恢复默认行为。此开关与帧生成无关。
- **工具**：`LARP_FRAMETIMES=<文件>` 记录每一帧的间隔；`LARP_PIPELINE_TRACE`、`LARP_PREPARE_ONLY`、`LARP_PREPARE_SAVE` 用来找出让驱动编译器崩溃的着色器。

### 提前准备纹理上传

以下两个开关作用于不同阶段，默认均关闭，可分别测试。启动前将相应变量设为 `1` 即可开启。设为 `0` 后重启即可关闭。

- **创建资源** — `LARP_MIP_BURST` 允许现有工作线程提前创建更多不超过 256 × 256 像素的单采样、非数组二维纹理。已准备好但尚未处理的纹理通常上限为 512 个。在分配器的显存目标值以下先预留 256 MiB，剩余空间每增加 512 KiB 可多准备一个，总数最多 2,048 个。无法取得显存余量时沿用原上限。输入队列和分配器检查保持不变。`LARP_GROW_COUNTS_COPIES` 默认将上次采样后已获准执行的复制计入显存增长估算。设为 `0` 可从估算中排除这些复制。
- **录制命令** — `LARP_MIP_EARLY` 允许辅助线程提前录制每批前 256 个操作中相互独立的上传命令。至少需要 32 个符合条件的上传操作，最多处理 4,096 个复制区域。若结果未能及时就绪或依赖关系发生变化，提交线程直接走常规路径，无需等待辅助线程。

### 复用较低分辨率的 mip 层级

启动前设置 `LARP_MIP_TAIL=1`，首次请求整张纹理时，若没有精确匹配，可复用兼容纹理中分辨率较低的层级。源纹理必须恰好多一个更精细的层级，已完成直接上传，并且是单平面、单采样、非数组的二维纹理。视图会隐藏多出的层级。

每张借用的源纹理按完整大小计入预算，只统计一次，最后一个使用者释放后才从预算中扣除。上限取 128 MiB 与纹理保留预算的四分之一中的较小值。只有确认显存余量至少为 256 MiB 时才允许复用。即使 `LARP_MIP_BURST=0` 也可使用。诊断版本中，`LARP_KEPT_CHECK=1` 会跳过此复用路径。要与默认画质对比，请设置 `LARP_MIP_TAIL=0`，重启后重复相同的相机移动。

## 配置要求

- **AMD Radeon 显卡**，支持 Direct3D 12、Shader Model 6.6 和硬件光线追踪。只在 RX 7900 XTX 上测试过。NVIDIA 显卡请直接用 [VODKA](https://github.com/skuza-oss/vodka)。
- Windows 10 或 11 x64，支持 AVX2 的 x86-64-v3 处理器。在 AMD Zen 5 处理器（Ryzen 9000）上，启动器会运行为其编译（AVX-512）的 `vodka-znver5.exe`；可在 设置 → 高级 → Zen 5 优化版本 中关闭。
- 程序旁边需要 Microsoft Direct3D 12 Agility SDK 1.620.2 和 AMD FidelityFX（`play.ps1` 会自动下载）。
- 你自己的 Xbox Series 版游戏副本。

## 更多

VODKA 自带的功能说明（超宽屏、键鼠操作、后期特效开关、Mod 等）、从源码构建的方法和完整致谢，请看[英文 README](README.md#using-it-from-vodkas-guide)。

## 许可证和致谢

vodka-rdna 和 VODKA 一样，使用 **GPL-3.0-or-later** 许可证。

- **VODKA**（skuza 及贡献者）是本分支的基础：除了上面的 AMD 改动，其余全部来自他们。[skuza-oss/vodka](https://github.com/skuza-oss/vodka)
- AMD 兼容措施移植自 **larpcity/larp** 的 AMD 版本和 **iceboerg00/larp-amd**。

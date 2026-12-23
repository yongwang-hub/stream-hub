# media-agent

独立 Rust 媒体代理进程，负责把 RTSP 等源转成浏览器可播的 HLS 地址。Go 管理面（`../server/`）通过 HTTP 下发控制指令并接收 `play_url`，音视频字节不经过 Go。

## 启动

```powershell
# 把 ffmpeg.exe 放到 vendor/ffmpeg/bin/ffmpeg.exe
# Windows 用 gyan.dev essentials/full build 的 exe 即可（单个文件，不需要 DLL）；
# Linux 可把 config.yaml 的 ffmpeg_bin 改为 "ffmpeg" 走 PATH。
cargo run --release
# 或 ./target/release/media-agent.exe
```

默认监听 `127.0.0.1:9001`，配置文件 `config.yaml`（所有路径相对配置文件所在目录）。

## 打包

```powershell
pnpm build:win        # → ../package/windows-amd64/media-agent-<版本>.<日期>/
# 或：node scripts/build.mjs
```

发布包内含 `media-agent.exe`、`config.yaml`、`vendor/ffmpeg/bin/ffmpeg.exe`（源文件存在才拷入，缺了会警告）、`hls/` 空目录。版本号默认读 `../server/package.json`，可用 `--version=X.Y.Z` 覆盖。

## HTTP 接口

控制接口需要 `Authorization: Bearer <token>`（与 `config.yaml` 的 `server.token` 一致）；`/healthz` 和 `/hls/*` 公开。

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/streams/start` | `{stream_id, source:{type,url}, output:{protocol}}` → `{play_url,provider,reused,...}`；同 ID 幂等 |
| `GET` | `/streams` | 列出运行中的流 |
| `GET` | `/streams/{id}` | 查询单条流状态，并刷新活跃时间 |
| `DELETE` | `/streams/{id}` | 停止拉流 |
| `GET` | `/healthz` | 探活 |

## 可插拔拉流方式

`config.yaml` 的 `providers` 用 `type` 注册；新增一种方式 = 在 `src/provider/` 加一个 `StreamProvider` 实现 + 配置里注册，Go 侧与前端不用改。

- `rtsp`：已实现，用 ffmpeg CLI 拉 RTSP → HLS 切片（`-c copy` 零转码，`-fflags +genpts` 处理源时间戳不连续）
- `hikvision_isapi` / `dahua_sdk`：配置占位，后期接厂商 SDK 时实现

## 参数说明

- `ffmpeg_bin`：ffmpeg 可执行文件位置
- `hls_root`：HLS 切片落盘目录，自动创建；配合 `delete_segments` 只保留最近几片
- `public_base_url`：写入 `play_url` 的浏览器可访问前缀
- `stream.idle_timeout_secs`：超过该秒数无请求（含浏览器拉 m3u8/ts）自动停流；0 = 不自动停
- `stream.max_streams`：并发流上限

# stream-hub

流媒体分发平台，由**两个独立程序**组成、放在同一个工作区下：

```
.
├── server/          Go 管理面：API + SSE + 前端 + 摄像机/频道/账号/配置管理
│   └── README.md    Go 侧详细文档（接口、配置、打包、开发）
└── media-agent/     Rust 媒体面：可插拔拉流 Provider（RTSP → HLS，后期接海康/大华 SDK）
    └── README.md    媒体代理详细文档
```

两者通过 HTTP + shared token 通信：**Go 只下发 RTSP 地址、接收 `play_url`**，音视频字节由媒体代理直接输出给浏览器，不经过 Go。这样 Go 侧始终 `CGO_ENABLED=0`、可跨平台交叉编译，厂商 SDK / ffmpeg 等原生依赖全部锁在 Rust 进程中。

## 快速启动

```powershell
# 1) 媒体代理（先拷 ffmpeg.exe 到 media-agent/vendor/ffmpeg/bin/）
cd media-agent
cargo run --release

# 2) Go 管理面（另开终端）
cd ..\server
go run ./cmd/server
# 打开 http://127.0.0.1:8080
```

两边 `config.yaml` 的 token 默认一致；分机部署时改 `server/config/config.yaml` 的 `media_service.base_url` 和 `media-agent/config.yaml` 的 `public_base_url`。

## 独立打包

```powershell
# Go 管理面 → package/windows-amd64/stream-hub-<版本>.<日期>/
cd server && pnpm build:win

# Rust 媒体面 → package/windows-amd64/media-agent-<版本>.<日期>/
cd ..\media-agent && pnpm build:win
```

两边产物统一输出到工作区根 `package/<平台>/`，同一个平台目录下能看到两个程序包；各自独立编译、独立打包、独立版本，互不依赖构建产物。

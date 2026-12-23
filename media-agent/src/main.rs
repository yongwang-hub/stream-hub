mod api;
mod config;
mod error;
mod manager;
mod provider;

use std::path::PathBuf;
use std::sync::Arc;

use tracing::info;

use crate::api::AppState;
use crate::manager::Manager;
use crate::provider::build_registry;

#[tokio::main]
async fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        // Windows 传统控制台不解析 ANSI 颜色转义码，会打印成一堆方框/乱码，这里统一关闭。
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "media_agent=info".into()),
        )
        .init();

    // --config <path>；默认读当前目录的 config.yaml。
    let args: Vec<String> = std::env::args().collect();
    let config_path = args
        .iter()
        .position(|a| a == "--config")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config.yaml"));

    let base_dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .canonicalize()
        .map_err(|e| format!("resolve config dir: {e}"))?;
    // Windows 上 canonicalize 会返回 \\?\D:\... 这种扩展路径，日志里不好看，
    // 去掉前缀（普通路径形式同样可被 Windows API 与 ffmpeg 正常识别）。
    #[cfg(windows)]
    let base_dir = {
        let s = base_dir.to_string_lossy();
        PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
    };

    let mut cfg = config::load(&config_path)?;
    // 所有路径统一转成绝对路径，后面无论工作目录怎么变都不会找错 ffmpeg / hls。
    cfg.ffmpeg_bin = config::resolve(&base_dir, &cfg.ffmpeg_bin)
        .to_string_lossy()
        .into_owned();
    cfg.hls_root = config::resolve(&base_dir, &cfg.hls_root)
        .to_string_lossy()
        .into_owned();
    let cfg = Arc::new(cfg);

    tokio::fs::create_dir_all(&cfg.hls_root)
        .await
        .map_err(|e| format!("create hls_root {}: {e}", cfg.hls_root))?;

    let registry = build_registry(&cfg);
    let manager = Manager::new(cfg.clone(), registry, base_dir);
    let state = AppState {
        manager: manager.clone(),
        config: cfg.clone(),
    };

    let app = api::router(state);

    let listener = tokio::net::TcpListener::bind(&cfg.server.addr)
        .await
        .map_err(|e| format!("bind {}: {e}", cfg.server.addr))?;

    info!("media-agent listening on http://{}", cfg.server.addr);
    info!("ffmpeg: {}", cfg.ffmpeg_bin);
    info!("hls root: {}", cfg.hls_root);
    info!("public base url: {}", cfg.public_base_url);
    info!("providers: {:?}", cfg.providers.keys().collect::<Vec<_>>());

    let reaper = tokio::spawn(manager.reap_loop());
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| format!("serve: {e}"))?;
    reaper.abort();
    info!("media-agent stopped");
    Ok(())
}

async fn shutdown_signal() {
    match tokio::signal::ctrl_c().await {
        Ok(()) => info!("ctrl-c received, shutting down"),
        Err(e) => tracing::error!("ctrl-c listener failed: {e}"),
    }
}

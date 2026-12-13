use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{Mutex, MutexGuard};

use crate::config::{resolve, Config};
use crate::error::{AppError, AppResult};
use crate::provider::{sanitize_stream_id, RuntimePaths, StartRequest, StreamProvider};

struct Entry {
    provider: String,
    child: Option<tokio::process::Child>,
    play_url: String,
    last_access: Instant,
    started_at: Instant,
}

pub struct Manager {
    streams: Mutex<HashMap<String, Entry>>,
    registry: HashMap<String, Box<dyn StreamProvider>>,
    config: Arc<Config>,
    base_dir: PathBuf,
}

#[derive(serde::Serialize)]
pub struct StartResponse {
    pub stream_id: String,
    pub provider: String,
    pub play_url: String,
    pub state: String,
    pub reused: bool,
}

#[derive(serde::Serialize)]
pub struct StreamStatus {
    pub stream_id: String,
    pub provider: String,
    pub state: String,
    pub play_url: String,
    pub uptime_secs: u64,
}

impl Manager {
    pub fn new(
        config: Arc<Config>,
        registry: HashMap<String, Box<dyn StreamProvider>>,
        base_dir: PathBuf,
    ) -> Arc<Self> {
        Arc::new(Self {
            streams: Mutex::new(HashMap::new()),
            registry,
            config,
            base_dir,
        })
    }

    async fn streams(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.streams.lock().await
    }

    /// 幂等启动：同 ID 已在跑就复用 play_url；否则调用对应 provider 拉流。
    pub async fn start(&self, req: StartRequest) -> AppResult<StartResponse> {
        let id = sanitize_stream_id(&req.stream_id)?;
        let mut entries = self.streams().await;

        if let Some(entry) = entries.get_mut(&id) {
            if running(entry)? {
                entry.last_access = Instant::now();
                return Ok(StartResponse {
                    stream_id: id,
                    provider: entry.provider.clone(),
                    play_url: entry.play_url.clone(),
                    state: "running".to_string(),
                    reused: true,
                });
            }
            // 进程已自然退出（源断了），清掉旧条目再起一条。
            entries.remove(&id);
        }

        let max = self.config.stream.max_streams;
        if max > 0 && entries.len() >= max {
            return Err(AppError::Conflict(format!(
                "stream limit reached ({max}); stop another stream first"
            )));
        }

        let provider_name = req.source.kind.clone();
        let provider = self.registry.get(&provider_name).ok_or_else(|| {
            AppError::BadRequest(format!(
                "provider '{provider_name}' is not available (disabled or not implemented)"
            ))
        })?;
        let pcfg = self.config.providers.get(&provider_name).ok_or_else(|| {
            AppError::BadRequest(format!("provider '{provider_name}' has no config section"))
        })?;

        let hls_root = resolve(&self.base_dir, &self.config.hls_root);
        let paths = RuntimePaths {
            ffmpeg_bin: resolve(&self.base_dir, &self.config.ffmpeg_bin),
            hls_stream_dir: hls_root.join(&id),
            hls_root,
            public_base_url: self.config.public_base_url.clone(),
        };

        let spawned = provider.start(&req, pcfg, &paths).await?;
        let resp = StartResponse {
            stream_id: id.clone(),
            provider: provider_name.clone(),
            play_url: spawned.play_url.clone(),
            state: "running".to_string(),
            reused: false,
        };
        entries.insert(
            id,
            Entry {
                provider: provider_name,
                child: spawned.child,
                play_url: spawned.play_url,
                last_access: Instant::now(),
                started_at: Instant::now(),
            },
        );
        Ok(resp)
    }

    pub async fn get(&self, id: &str) -> AppResult<StreamStatus> {
        let mut entries = self.streams().await;
        let entry = entries
            .get_mut(id)
            .ok_or_else(|| AppError::NotFound(format!("stream '{id}' not found")))?;
        entry.last_access = Instant::now();
        let is_running = running(entry)?;
        status_of(id, entry, is_running)
    }

    pub async fn list(&self) -> Vec<StreamStatus> {
        let mut entries = self.streams().await;
        let mut out = Vec::with_capacity(entries.len());
        for (id, entry) in entries.iter_mut() {
            let is_running = running(entry).unwrap_or(false);
            if let Ok(s) = status_of(id, entry, is_running) {
                out.push(s);
            }
        }
        out
    }

    pub async fn stop(&self, id: &str) -> AppResult<bool> {
        let mut entry = self.streams().await.remove(id);
        if let Some(child) = entry.as_mut().and_then(|e| e.child.as_mut()) {
            kill_child(self.config.stream.stop_timeout_secs, child).await?;
            Ok(true)
        } else {
            Ok(entry.is_some())
        }
    }

    /// 浏览器命中 /hls/<id>/... 时刷新活跃时间，避免"正在看却被 idle 回收"。
    pub async fn touch(&self, id: &str) {
        if let Some(entry) = self.streams().await.get_mut(id) {
            entry.last_access = Instant::now();
        }
    }

    /// 每 10 秒扫描：进程自然退出 / 超过 idle_timeout 没访问 → 停掉并移除。
    pub async fn reap_loop(self: Arc<Self>) {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            ticker.tick().await;
            let idle = self.config.stream.idle_timeout_secs;
            let mut to_remove = Vec::new();
            {
                let mut entries = self.streams().await;
                for (id, entry) in entries.iter_mut() {
                    let exited = match entry.child.as_mut() {
                        Some(c) => matches!(c.try_wait(), Ok(Some(_))),
                        None => false,
                    };
                    let stale = idle > 0 && entry.last_access.elapsed().as_secs() >= idle;
                    if exited || stale {
                        if let Some(child) = entry.child.as_mut() {
                            let _ = kill_child(self.config.stream.stop_timeout_secs, child).await;
                        }
                        to_remove.push(id.clone());
                    }
                }
                for id in &to_remove {
                    entries.remove(id);
                    tracing::info!(stream_id = %id, "stream stopped (exited or idle)");
                }
            }
        }
    }
}

fn status_of(id: &str, entry: &Entry, is_running: bool) -> AppResult<StreamStatus> {
    Ok(StreamStatus {
        stream_id: id.to_string(),
        provider: entry.provider.clone(),
        state: if is_running { "running" } else { "stopped" }.to_string(),
        play_url: entry.play_url.clone(),
        uptime_secs: entry.started_at.elapsed().as_secs(),
    })
}

fn running(entry: &mut Entry) -> AppResult<bool> {
    match entry.child.as_mut() {
        Some(c) => c
            .try_wait()
            .map(|status| status.is_none())
            .map_err(|e| AppError::Internal(format!("check ffmpeg status: {e}"))),
        None => Ok(true),
    }
}

async fn kill_child(secs: u64, child: &mut tokio::process::Child) -> AppResult<()> {
    match tokio::time::timeout(std::time::Duration::from_secs(secs.max(1)), child.kill()).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(AppError::Internal(format!("kill ffmpeg: {e}"))),
        Err(_) => Err(AppError::Internal("kill ffmpeg timed out".to_string())),
    }
}

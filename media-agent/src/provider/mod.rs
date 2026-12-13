use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::config::{Config, ProviderConfig};
use crate::error::{AppError, AppResult};

pub mod rtsp;

/// Go → media-agent 的 start 请求体。
#[derive(Debug, Deserialize)]
pub struct StartRequest {
    /// 稳定流 ID，同一 ID 重复 start 直接复用已有流（幂等）。
    pub stream_id: String,
    pub source: SourceSpec,
    #[serde(default)]
    pub output: Option<OutputSpec>,
}

#[derive(Debug, Deserialize)]
pub struct SourceSpec {
    #[serde(rename = "type")]
    pub kind: String,
    /// RTSP 地址；后期厂商 provider 可改用它传设备编号。
    pub url: Option<String>,
    /// provider 可识别的可选覆盖参数（如 username/password/通道号）。
    /// 预留给未来的海康/大华 provider；rtsp provider 暂不使用。
    #[serde(default)]
    #[allow(dead_code)]
    pub options: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct OutputSpec {
    /// 目前只支持 hls；预留 flv/webrtc。
    pub protocol: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub options: HashMap<String, serde_json::Value>,
}

/// 启动一条流所需的运行时路径信息。
#[derive(Debug, Clone)]
pub struct RuntimePaths {
    pub ffmpeg_bin: PathBuf,
    #[allow(dead_code)]
    pub hls_root: PathBuf,
    pub hls_stream_dir: PathBuf,
    pub public_base_url: String,
}

/// 一条已启动的流。child 为 None 表示 provider 不使用外部进程（如未来的 SDK provider）。
pub struct SpawnedStream {
    pub child: Option<tokio::process::Child>,
    pub play_url: String,
}

/// 所有拉流方式必须实现的接口。新增一种方式 = 加一个实现 + config.yaml 注册。
#[async_trait]
pub trait StreamProvider: Send + Sync {
    #[allow(dead_code)]
    fn kind(&self) -> &'static str;

    async fn start(
        &self,
        req: &StartRequest,
        cfg: &ProviderConfig,
        paths: &RuntimePaths,
    ) -> AppResult<SpawnedStream>;
}

/// 按 config.yaml 构造 provider 注册表。未实现的类型不会被注册，
/// start 时返回明确的 "provider not available" 而不是 panic。
pub fn build_registry(cfg: &Config) -> HashMap<String, Box<dyn StreamProvider>> {
    let mut registry: HashMap<String, Box<dyn StreamProvider>> = HashMap::new();
    for (name, pcfg) in &cfg.providers {
        if !pcfg.enabled {
            tracing::info!(provider = %name, "provider disabled");
            continue;
        }
        match pcfg.kind.as_str() {
            "rtsp" => {
                registry.insert(name.clone(), Box::new(rtsp::RtspProvider));
                tracing::info!(provider = %name, "provider registered");
            }
            // 预留：hikvision_isapi / dahua_sdk 在这里注册新实现。
            other => tracing::warn!(provider = %name, kind = %other, "provider type not implemented"),
        }
    }
    registry
}

/// stream_id 只允许安全字符，防止路径穿越（拼接 HLS 目录用）。
pub fn sanitize_stream_id(id: &str) -> AppResult<String> {
    let id = id.trim();
    if id.is_empty() || id.len() > 128 {
        return Err(AppError::BadRequest(
            "stream_id must be 1..128 characters".to_string(),
        ));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::BadRequest(
            "stream_id only allows letters, digits, '-' and '_'".to_string(),
        ));
    }
    Ok(id.to_string())
}

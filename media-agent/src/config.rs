use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    /// ffmpeg 可执行文件；相对路径按配置文件所在目录解析。
    pub ffmpeg_bin: String,
    /// HLS 切片目录；相对路径按配置文件所在目录解析。
    pub hls_root: String,
    /// 浏览器可访问的播放地址前缀。
    pub public_base_url: String,
    #[serde(default)]
    pub stream: StreamConfig,
    /// 拉流方式注册表；key 是 Go 请求里的 source.type。
    pub providers: HashMap<String, ProviderConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    pub addr: String,
    /// 为空时不校验（本地调试用）。
    #[serde(default)]
    pub token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamConfig {
    #[serde(default = "default_idle_timeout")]
    pub idle_timeout_secs: u64,
    #[serde(default = "default_max_streams")]
    pub max_streams: usize,
    #[serde(default = "default_stop_timeout")]
    pub stop_timeout_secs: u64,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            idle_timeout_secs: default_idle_timeout(),
            max_streams: default_max_streams(),
            stop_timeout_secs: default_stop_timeout(),
        }
    }
}

fn default_idle_timeout() -> u64 {
    300
}
fn default_max_streams() -> usize {
    16
}
fn default_stop_timeout() -> u64 {
    5
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderConfig {
    /// 实际类型；目前只有 rtsp 有实现。
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub enabled: bool,
    // RTSP provider 的参数；其它 provider 可复用这些字段或以后扩展。
    #[serde(default = "default_transport")]
    pub transport: String,
    #[serde(default = "default_timeout", alias = "rw_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_segment")]
    pub segment_secs: u64,
    #[serde(default = "default_playlist_size")]
    pub playlist_size: usize,
    #[serde(default = "default_copy_codec")]
    pub copy_codec: bool,
}

fn default_transport() -> String {
    "tcp".to_string()
}
fn default_timeout() -> u64 {
    5
}
fn default_segment() -> u64 {
    2
}
fn default_playlist_size() -> usize {
    3
}
fn default_copy_codec() -> bool {
    true
}

/// 相对路径按配置文件所在目录解析，避免换启动目录就找不到 ffmpeg / hls。
pub fn resolve(base: &Path, value: &str) -> PathBuf {
    let p = PathBuf::from(value);
    let joined = if p.is_absolute() { p } else { base.join(p) };
    // 规整 "./"、".." 等冗余片段，日志里的路径更干净（不要求路径已存在）。
    let mut clean = PathBuf::new();
    for comp in joined.components() {
        match comp {
            std::path::Component::CurDir => {}
            other => clean.push(other.as_os_str()),
        }
    }
    clean
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("read config {}: {e}", path.display()))?;
    serde_yaml::from_str(&text).map_err(|e| format!("parse config {}: {e}", path.display()))
}

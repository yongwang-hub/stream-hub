use async_trait::async_trait;
use std::process::Stdio;
use tokio::process::Command;

use super::{RuntimePaths, SpawnedStream, StartRequest, StreamProvider};
use crate::config::ProviderConfig;
use crate::error::{AppError, AppResult};

/// RTSP 拉流 provider：ffmpeg CLI → HLS 切片。
/// 不解码到内存，零转码时 CPU 开销几乎为零；所有原生依赖锁在本进程里。
pub struct RtspProvider;

#[async_trait]
impl StreamProvider for RtspProvider {
    fn kind(&self) -> &'static str {
        "rtsp"
    }

    async fn start(
        &self,
        req: &StartRequest,
        cfg: &ProviderConfig,
        paths: &RuntimePaths,
    ) -> AppResult<SpawnedStream> {
        let url = req.source.url.as_deref().unwrap_or("").trim();
        if !(url.starts_with("rtsp://") || url.starts_with("rtsps://")) {
            return Err(AppError::BadRequest(
                "RTSP provider requires an rtsp:// or rtsps:// source url".to_string(),
            ));
        }

        let protocol = req
            .output
            .as_ref()
            .and_then(|o| o.protocol.as_deref())
            .unwrap_or("hls");
        if protocol != "hls" {
            return Err(AppError::BadRequest(format!(
                "unsupported output protocol '{protocol}', only hls is available"
            )));
        }

        let dir = &paths.hls_stream_dir;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| AppError::Internal(format!("create HLS dir {}: {e}", dir.display())))?;

        let mut args: Vec<String> = vec![
            "-hide_banner".into(),
            "-loglevel".into(),
            "warning".into(),
            "-nostdin".into(),
            // 部分 IPC 的 RTSP 源时间戳不连续（实测本机海康），重新生成 PTS 避免切片时报 Non-monotonic DTS。
            "-fflags".into(),
            "+genpts".into(),
            "-rtsp_transport".into(),
            cfg.transport.clone(),
            // RTSP demuxer 的 socket I/O 超时（微秒）。用 -timeout 而不是 -rw_timeout：
            // 后者只在部分 full build 的 AVFormat 通用选项里存在，gyan.dev essentials build 不认。
            "-timeout".into(),
            (cfg.timeout_secs * 1_000_000).to_string(),
            "-i".into(),
            url.to_string(),
        ];

        if cfg.copy_codec {
            args.push("-c".into());
            args.push("copy".into());
        } else {
            args.push("-c:v".into());
            args.push("libx264".into());
            args.push("-preset".into());
            args.push("veryfast".into());
            args.push("-c:a".into());
            args.push("aac".into());
        }

        let index = dir.join("index.m3u8");
        let segments = dir.join("seg_%03d.ts");
        args.extend([
            "-f".into(),
            "hls".into(),
            "-hls_time".into(),
            cfg.segment_secs.to_string(),
            "-hls_list_size".into(),
            cfg.playlist_size.to_string(),
            "-hls_flags".into(),
            "delete_segments".into(),
            "-hls_segment_filename".into(),
            segments.to_string_lossy().into_owned(),
            index.to_string_lossy().into_owned(),
        ]);

        // stderr 写进流目录，便于排查「地址错了/源离线」；stdout 丢弃。
        let log_path = dir.join("ffmpeg.log");
        let log = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .await
            .map_err(|e| AppError::Internal(format!("open ffmpeg log: {e}")))?;

        let mut cmd = Command::new(&paths.ffmpeg_bin);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log.into_std().await))
            .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|e| {
            AppError::ServiceUnavailable(format!(
                "spawn ffmpeg at {} failed: {e}. Put ffmpeg.exe into vendor/ffmpeg/bin/ or fix ffmpeg_bin in config.yaml",
                paths.ffmpeg_bin.display()
            ))
        })?;

        // 给 ffmpeg 一点时间暴露「立即失败」的情况（源不可达、参数错误等），
        // 避免 Go 侧拿到一个看似成功但实际已退出的 play_url。
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        if let Some(status) = child.try_wait().map_err(|e| {
            AppError::Internal(format!("check ffmpeg status: {e}"))
        })? {
            return Err(AppError::BadRequest(format!(
                "ffmpeg exited immediately with {status}; see {}",
                log_path.display()
            )));
        }

        Ok(SpawnedStream {
            child: Some(child),
            play_url: format!(
                "{}/hls/{}/index.m3u8",
                paths.public_base_url.trim_end_matches('/'),
                // stream_id 已在 manager 里做过白名单校验
                super::sanitize_stream_id(&req.stream_id)?
            ),
        })
    }
}

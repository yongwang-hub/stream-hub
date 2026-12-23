<script lang="ts">
  import { untrack } from 'svelte';

  // 轻量 HLS 播放器：给一个 m3u8 地址就出画面，并带视频墙常用的底部工具条。
  // Safari 原生支持 HLS 直接喂 video；其它浏览器按需懒加载 hls.js。
  // 工具条按钮参考公司 xc-monorepo 的 XcLivePlayer：暂停/音量/录制/拉伸/截图/最大化。
  // 录制走浏览器 MediaRecorder（captureStream），不依赖后端录制服务；截图用 canvas 下载 PNG。
  let {
    src,
    name = '',
    muted = true,
  }: {
    src: string;
    name?: string;
    muted?: boolean;
  } = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let videoEl = $state<HTMLVideoElement | null>(null);
  let error = $state('');
  let paused = $state(false);
  let isMuted = $state(untrack(() => muted));
  let volume = $state(0.8);
  let stretched = $state(false);
  let recording = $state(false);
  let isFullscreen = $state(false);

  let hls: { destroy: () => void; liveSyncPosition?: number | null } | null = null;
  let recorder: MediaRecorder | null = null;
  let chunks: Blob[] = [];
  let disposed = false;

  function stamp(): string {
    const d = new Date();
    const p = (n: number): string => String(n).padStart(2, '0');
    return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
  }

  function download(blob: Blob, ext: string): void {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${name || 'camera'}-${stamp()}.${ext}`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function stopRecording(downloadFile: boolean): void {
    if (recorder && recorder.state !== 'inactive') {
      recorder.onstop = () => {
        if (downloadFile && chunks.length) {
          download(new Blob(chunks, { type: recorder?.mimeType || 'video/webm' }), 'webm');
        }
        chunks = [];
        recording = false;
      };
      recorder.stop();
    } else {
      recording = false;
    }
  }

  function toggleRecord(): void {
    const video = videoEl;
    if (recording) {
      stopRecording(true);
      return;
    }
    const capture =
      video && (video as HTMLVideoElement & { captureStream?: () => MediaStream }).captureStream;
    if (!video || typeof MediaRecorder === 'undefined' || !capture) {
      error = '当前浏览器不支持录制';
      return;
    }
    const mime = ['video/webm;codecs=vp8,opus', 'video/webm'].find((m) =>
      MediaRecorder.isTypeSupported(m),
    );
    try {
      recorder = new MediaRecorder(capture.call(video), mime ? { mimeType: mime } : undefined);
      chunks = [];
      recorder.ondataavailable = (e) => {
        if (e.data.size) chunks.push(e.data);
      };
      recorder.onerror = () => {
        error = '录制失败';
        recording = false;
      };
      recorder.start(1000);
      recording = true;
      error = '';
    } catch {
      error = '无法开始录制';
    }
  }

  function snapshot(): void {
    const video = videoEl;
    if (!video || !video.videoWidth) {
      error = '画面尚未就绪';
      return;
    }
    const canvas = document.createElement('canvas');
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.drawImage(video, 0, 0);
    try {
      canvas.toBlob((blob) => {
        if (blob) download(blob, 'png');
        else error = '截图失败';
      }, 'image/png');
      error = '';
    } catch {
      error = '截图失败';
    }
  }

  async function togglePause(): Promise<void> {
    const video = videoEl;
    if (!video) return;
    if (video.paused) {
      // HLS 直播暂停后可能落后实时边缘，恢复时同步到最新位置
      if (hls?.liveSyncPosition != null) {
        try {
          video.currentTime = hls.liveSyncPosition;
        } catch {
          // 忽略尚未加载元数据的情况
        }
      }
      try {
        await video.play();
      } catch {
        // 浏览器自动播放策略拦截时不报错
      }
    } else {
      video.pause();
    }
  }

  function toggleMute(): void {
    const video = videoEl;
    if (!video) return;
    video.muted = !video.muted;
    isMuted = video.muted;
  }

  function setVolume(next: number): void {
    const video = videoEl;
    if (!video) return;
    volume = next;
    video.volume = next;
    video.muted = next === 0;
    isMuted = video.muted;
  }

  async function toggleFullscreen(): Promise<void> {
    if (document.fullscreenElement) {
      await document.exitFullscreen();
    } else {
      await containerEl?.requestFullscreen?.();
    }
  }

  $effect(() => {
    const onFullscreenChange = (): void => {
      isFullscreen = document.fullscreenElement === containerEl;
    };
    document.addEventListener('fullscreenchange', onFullscreenChange);
    return () => document.removeEventListener('fullscreenchange', onFullscreenChange);
  });

  $effect(() => {
    const video = videoEl;
    if (!video || !src) return;
    let disposedStream = false;
    stopRecording(false);
    error = '';
    // 只在 src 切换时同步初始音量，避免静音/调音量触发整个 HLS 实例重建
    video.muted = untrack(() => isMuted);
    video.volume = untrack(() => volume);

    const play = (): void => {
      void video.play().catch(() => {
        // 自动播放被浏览器策略拦住时不算错误：用户点一下按钮即可播放。
      });
    };
    const onPlay = (): void => {
      paused = false;
    };
    const onPause = (): void => {
      paused = true;
    };
    video.addEventListener('play', onPlay);
    video.addEventListener('pause', onPause);

    if (video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = src;
      play();
    } else {
      void import('hls.js')
        .then(({ default: Hls }) => {
          if (disposed || disposedStream) return;
          if (!Hls.isSupported()) {
            error = '当前浏览器不支持 HLS 播放';
            return;
          }
          const instance = new Hls({ enableWorker: true, lowLatencyMode: true });
          hls = instance;
          instance.loadSource(src);
          instance.attachMedia(video);
          instance.on(Hls.Events.ERROR, (_event: unknown, data: { fatal?: boolean; details?: string }) => {
            if (data?.fatal) error = `播放失败：${data.details ?? '未知错误'}`;
          });
          play();
        })
        .catch(() => {
          if (!disposed) error = '播放器加载失败';
        });
    }

    return () => {
      disposedStream = true;
      stopRecording(false);
      video.removeEventListener('play', onPlay);
      video.removeEventListener('pause', onPause);
      hls?.destroy();
      hls = null;
      video.removeAttribute('src');
      video.load();
    };
  });

  $effect(() => {
    return () => {
      disposed = true;
      stopRecording(false);
    };
  });
</script>

<div bind:this={containerEl} class="relative h-full w-full bg-black">
  <!-- crossorigin 保证 Safari 原生 HLS 截图时 canvas 不被跨域污染；media-agent 已开 CORS -->
  <video
    bind:this={videoEl}
    class="h-full w-full {stretched ? 'object-fill' : 'object-contain'}"
    autoplay
    muted={isMuted}
    playsinline
    crossorigin="anonymous"
    onclick={() => void videoEl?.play().catch(() => {})}
  ></video>

  {#if recording}
    <span class="pointer-events-none absolute left-2 top-6 z-10 h-2.5 w-2.5 animate-pulse rounded-full bg-red-600"></span>
  {/if}

  {#if error}
    <div
      class="absolute inset-0 z-20 flex items-center justify-center bg-black/70 px-3 text-center text-xs text-white"
    >
      {error}
    </div>
  {/if}

  <!-- 底部控制条：对齐公司 XcLivePlayer 的按钮顺序与观感 -->
  <div
    class="absolute inset-x-0 bottom-0 z-10 flex h-10 items-center justify-between gap-2 bg-gradient-to-t from-black/75 via-black/45 to-transparent px-3 text-white/90"
    onclick={(e) => e.stopPropagation()}
    role="presentation"
  >
    <div class="flex items-center gap-2">
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/20"
        title={paused ? '播放' : '暂停'}
        onclick={() => void togglePause()}
      >
        {#if paused}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z" /></svg>
        {:else}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h4v14H6zm8 0h4v14h-4z" /></svg>
        {/if}
      </button>
      <div class="group flex items-center gap-1">
        <button
          type="button"
          class="rounded p-1 transition-colors hover:bg-white/20"
          title={isMuted ? '取消静音' : '静音'}
          onclick={toggleMute}
        >
          {#if isMuted}
            <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M16.5 12c0-1.77-1.02-3.29-2.5-4.03v2.21l2.45 2.45c.03-.2.05-.41.05-.63zm2.5 0c0 .94-.2 1.82-.54 2.64l1.51 1.51A8.8 8.8 0 0 0 21 12c0-4.28-2.99-7.86-7-8.77v2.06c2.89.86 5 3.54 5 6.71zM4.27 3 3 4.27 7.73 9H3v6h4l5 5v-6.73l4.25 4.25c-.67.52-1.42.93-2.25 1.18v2.06a8.99 8.99 0 0 0 3.69-1.81L19.73 21 21 19.73l-9-9L4.27 3zM12 4 9.91 6.09 12 8.18V4z" /></svg>
          {:else}
            <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z" /></svg>
          {/if}
        </button>
        <input
          type="range"
          min="0"
          max="1"
          step="0.05"
          value={isMuted ? 0 : volume}
          oninput={(e) => setVolume(Number((e.currentTarget as HTMLInputElement).value))}
          class="w-0 opacity-0 transition-all duration-150 group-hover:w-16 group-hover:opacity-100 accent-white"
          aria-label="音量"
        />
      </div>
    </div>

    <div class="flex items-center gap-1 text-[12px]">
      <button
        type="button"
        class="flex items-center gap-1 rounded px-2 py-1 transition-colors hover:bg-white/20 {recording ? 'text-red-400' : ''}"
        title={recording ? '停止录制并下载' : '开始录制'}
        onclick={toggleRecord}
      >
        {#if recording}
          <span class="h-2 w-2 rounded-full bg-red-500"></span>停止
        {:else}
          录制
        {/if}
      </button>
      <button
        type="button"
        class="rounded px-2 py-1 transition-colors hover:bg-white/20 {stretched ? 'bg-white/20' : ''}"
        title={stretched ? '恢复比例' : '拉伸铺满'}
        onclick={() => (stretched = !stretched)}
      >
        拉伸
      </button>
      <button
        type="button"
        class="rounded px-2 py-1 transition-colors hover:bg-white/20"
        title="截图并下载"
        onclick={snapshot}
      >
        截图
      </button>
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/20"
        title={isFullscreen ? '退出最大化' : '最大化'}
        onclick={() => void toggleFullscreen()}
      >
        {#if isFullscreen}
          <svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><path d="M5 16h3v3h2v-5H5v2zm3-8H5v2h5V5H8v3zm6 11h2v-3h3v-2h-5v5zm2-11V5h-2v5h5V8h-3z" /></svg>
        {:else}
          <svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><path d="M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z" /></svg>
        {/if}
      </button>
    </div>
  </div>
</div>

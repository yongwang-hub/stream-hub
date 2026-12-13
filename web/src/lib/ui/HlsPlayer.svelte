<script lang="ts">
  // 极简 HLS 播放器：只做「给一个 m3u8 地址就出画面」。
  // Safari 原生支持 HLS 直接喂 video；其它浏览器才按需懒加载 hls.js。
  // 不引入公司那套 XcLivePlayer / video.js / 协议探测，保持前端轻量。
  let {
    src,
    muted = true,
  }: {
    src: string;
    muted?: boolean;
  } = $props();

  let videoEl = $state<HTMLVideoElement | null>(null);
  let error = $state('');

  $effect(() => {
    const video = videoEl;
    if (!video || !src) return;
    let hls: { destroy: () => void } | null = null;
    let disposed = false;
    error = '';

    const play = (): void => {
      void video.play().catch(() => {
        // 自动播放被浏览器策略拦住时不算错误：用户点一下画面即可播放。
      });
    };

    if (video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = src;
      play();
    } else {
      void import('hls.js')
        .then(({ default: Hls }) => {
          if (disposed) return;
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
      disposed = true;
      hls?.destroy();
      video.removeAttribute('src');
      video.load();
    };
  });
</script>

<div class="relative h-full w-full bg-black">
  <video
    bind:this={videoEl}
    class="h-full w-full object-contain"
    autoplay
    {muted}
    playsinline
    onclick={() => void videoEl?.play().catch(() => {})}
  ></video>
  {#if error}
    <div
      class="absolute inset-0 flex items-center justify-center bg-black/70 px-3 text-center text-xs text-white"
    >
      {error}
    </div>
  {/if}
</div>

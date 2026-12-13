// One-command build: 前端 → Go 管理面包 + Rust 媒体面包（Windows 才打 Rust 包）。
// 产物（每个目标两个平级目录，同版本号+日期）：
//   package/stream-hub-<tag>-<version>.<YYMMDD>/   stream-hub(.exe) + dist/ + config/config.yaml
//   package/media-agent-<tag>-<version>.<YYMMDD>/  media-agent(.exe) + config.yaml + vendor/ffmpeg/bin/ + hls/
// Flags: --win (Windows/amd64，默认), --amd64 (Linux/amd64), --arm64 (Linux/arm64)
//   --version=X.Y.Z 覆盖版本（自动加 V）  --skip-build 跳过前端构建
//   --server-only 只打 Go 包  --media-only 只打 Rust 包
// 规则：Go 全平台可交叉编译；Rust 只在 Windows 目标打包，Linux 目标跳过并提示到对应平台构建。
import { execSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';

const args = process.argv.slice(2);
const hasAmd = args.includes('--amd64');
const hasArm = args.includes('--arm64');
const skipBuild = args.includes('--skip-build');
const serverOnly = args.includes('--server-only');
const mediaOnly = args.includes('--media-only');
const buildServer = !mediaOnly;
const buildMedia = !serverOnly;

function pkgVersion() {
  try {
    return JSON.parse(readFileSync('package.json', 'utf8')).version || '0.0.0';
  } catch {
    return '0.0.0';
  }
}
const versionArg = args.find((a) => a.startsWith('--version='));
const rawVersion = versionArg ? versionArg.slice('--version='.length) : pkgVersion();
const version = rawVersion.startsWith('V') ? rawVersion : 'V' + rawVersion;

const d = new Date();
const yymmdd = `${String(d.getFullYear()).slice(2)}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`;

const GOOS = hasAmd || hasArm ? 'linux' : 'windows';
const GOARCH = hasArm ? 'arm64' : 'amd64';
const tag = `${GOOS}-${GOARCH}`;
const ext = GOOS === 'windows' ? '.exe' : '';

// 先按平台分一层，再放各程序包：package/<tag>/<程序>-<版本>.<日期>/
// 平台前缀不再重复出现在子目录名里（父目录已体现），后期多平台一眼可辨。
const platformDir = `package/${tag}`;
const serverDir = `${platformDir}/stream-hub-${version}.${yymmdd}`;
const mediaDir = `${platformDir}/media-agent-${version}.${yymmdd}`;

let step = 0;
const total = (skipBuild ? 0 : 1) + (buildServer ? 3 : 0) + (buildMedia && GOOS === 'windows' ? 3 : 0);
const next = () => `[${++step}/${total}]`;

// ---------------- Go 管理面包 ----------------
if (buildServer) {
  if (!skipBuild) {
    console.log(`${next()} building frontend (pnpm -C web build) ...`);
    execSync('pnpm -C web build', { stdio: 'inherit' });
  }

  console.log(`${next()} copying dist + config -> ${serverDir} ...`);
  rmSync(serverDir, { recursive: true, force: true });
  mkdirSync(`${serverDir}/config`, { recursive: true });
  cpSync('web/dist', `${serverDir}/dist`, { recursive: true });
  cpSync('config/config.yaml', `${serverDir}/config/config.yaml`);

  console.log(`${next()} building Go server ${tag} (CGO_ENABLED=0) ...`);
  execSync(`go build -trimpath -ldflags "-s -w -X main.Version=${version}" -o ${serverDir}/stream-hub${ext} ./cmd/server`, {
    stdio: 'inherit',
    env: { ...process.env, GOOS, GOARCH, CGO_ENABLED: '0' },
  });
}

// ---------------- Rust 媒体面包（仅 Windows 目标）----------------
if (buildMedia) {
  if (GOOS !== 'windows') {
    console.log(`\n[skip] Rust media-agent: ${tag} 交叉编译需要对应平台工具链，已在 Windows 目标时才会打包。`);
    console.log('       需要在 Linux 上运行媒体代理时，请到该平台执行 cargo build --release。');
  } else {
    console.log(`${next()} building Rust media-agent (cargo build --release) ...`);
    execSync('cargo build --release', {
      stdio: 'inherit',
      cwd: 'media-agent',
    });

    console.log(`${next()} copying media-agent binary + config -> ${mediaDir} ...`);
    rmSync(mediaDir, { recursive: true, force: true });
    mkdirSync(`${mediaDir}/vendor/ffmpeg/bin`, { recursive: true });
    mkdirSync(`${mediaDir}/hls`, { recursive: true });
    cpSync('media-agent/target/release/media-agent.exe', `${mediaDir}/media-agent.exe`);
    cpSync('media-agent/config.yaml', `${mediaDir}/config.yaml`);

    console.log(`${next()} copying ffmpeg.exe (if present) ...`);
    const ffmpegSrc = 'media-agent/vendor/ffmpeg/bin/ffmpeg.exe';
    if (existsSync(ffmpegSrc)) {
      cpSync(ffmpegSrc, `${mediaDir}/vendor/ffmpeg/bin/ffmpeg.exe`);
      console.log('       ffmpeg.exe included.');
    } else {
      console.warn(`       [warn] ${ffmpegSrc} not found — 发布包里没有 ffmpeg，启动媒体代理前请手动拷入该目录。`);
    }
  }
}

console.log('\ndone.');
if (buildServer) console.log(`  Go server : ${serverDir}/  ->  cd ${serverDir} && ./stream-hub${ext}`);
if (buildMedia && GOOS === 'windows') console.log(`  media agent: ${mediaDir}/  ->  cd ${mediaDir} && ./media-agent.exe`);

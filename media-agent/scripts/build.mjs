// media-agent 独立打包：cargo build --release -> ../package/<tag>/media-agent-<version>.<YYMMDD>/
// 用法：node scripts/build.mjs [--version=X.Y.Z] [--skip-build]
// 产物含 media-agent.exe、config.yaml、vendor/ffmpeg/bin/ffmpeg.exe（存在才拷）、hls/。
// Go 管理面是独立程序，在 ../../server/ 单独构建与打包，本脚本不碰 Go。
import { execSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';

const args = process.argv.slice(2);
const skipBuild = args.includes('--skip-build');

function pkgVersion() {
  try {
    return JSON.parse(readFileSync('../server/package.json', 'utf8')).version || '0.0.0';
  } catch {
    return '0.0.0';
  }
}
const versionArg = args.find((a) => a.startsWith('--version='));
const rawVersion = versionArg ? versionArg.slice('--version='.length) : pkgVersion();
const version = rawVersion.startsWith('V') ? rawVersion : 'V' + rawVersion;

const d = new Date();
const yymmdd = `${String(d.getFullYear()).slice(2)}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`;
const tag = `${process.platform === 'win32' ? 'windows' : process.platform}-${process.arch === 'x64' ? 'amd64' : process.arch}`;
const ext = process.platform === 'win32' ? '.exe' : '';
const dir = `../package/${tag}/media-agent-${version}.${yymmdd}`;

let step = 0;
const total = (skipBuild ? 0 : 1) + 3;
const next = () => `[${++step}/${total}]`;

if (!skipBuild) {
  console.log(`${next()} building Rust media-agent (cargo build --release) ...`);
  execSync('cargo build --release', { stdio: 'inherit' });
}

console.log(`${next()} copying binary + config -> ${dir} ...`);
rmSync(dir, { recursive: true, force: true });
mkdirSync(`${dir}/vendor/ffmpeg/bin`, { recursive: true });
mkdirSync(`${dir}/hls`, { recursive: true });
cpSync(`target/release/media-agent${ext}`, `${dir}/media-agent${ext}`);
cpSync('config.yaml', `${dir}/config.yaml`);

console.log(`${next()} copying ffmpeg.exe (if present) ...`);
const ffmpegSrc = `vendor/ffmpeg/bin/ffmpeg${ext}`;
if (existsSync(ffmpegSrc)) {
  cpSync(ffmpegSrc, `${dir}/vendor/ffmpeg/bin/ffmpeg${ext}`);
  console.log('       ffmpeg included.');
} else {
  console.warn(`       [warn] ${ffmpegSrc} not found — 启动媒体代理前请手动拷入该目录。`);
}

console.log(`\ndone. package at ${dir}/  ->  cd ${dir} && ./media-agent${ext}`);

// One-command build（Go 管理面）：前端 -> dist -> Go 二进制 -> config。
// 产物：../package/<tag>/stream-hub-<version>.<YYMMDD>/（含 stream-hub(.exe)、dist/、config/config.yaml）
// Flags: --win (Windows/amd64，默认), --amd64 (Linux/amd64), --arm64 (Linux/arm64)
//   --version=X.Y.Z 覆盖版本（自动加 V）  --skip-build 跳过前端构建
// 媒体代理是独立程序，在 ../media-agent/ 单独构建与打包，本脚本不碰 Rust。
import { execSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync } from 'node:fs';

const args = process.argv.slice(2);
const hasAmd = args.includes('--amd64');
const hasArm = args.includes('--arm64');
const skipBuild = args.includes('--skip-build');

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
const dir = `../package/${tag}/stream-hub-${version}.${yymmdd}`;
const binName = `stream-hub${ext}`;

let step = 0;
const total = (skipBuild ? 0 : 1) + 2;
const next = () => `[${++step}/${total}]`;

if (!skipBuild) {
  console.log(`${next()} building frontend (pnpm -C web build) ...`);
  execSync('pnpm -C web build', { stdio: 'inherit' });
}

console.log(`${next()} copying dist + config -> ${dir} ...`);
rmSync(dir, { recursive: true, force: true });
mkdirSync(`${dir}/config`, { recursive: true });
cpSync('web/dist', `${dir}/dist`, { recursive: true });
cpSync('config/config.yaml', `${dir}/config/config.yaml`);

console.log(`${next()} building Go server ${tag} (CGO_ENABLED=0) ...`);
execSync(`go build -trimpath -ldflags "-s -w -X main.Version=${version}" -o ${dir}/${binName} ./cmd/server`, {
  stdio: 'inherit',
  env: { ...process.env, GOOS, GOARCH, CGO_ENABLED: '0' },
});

console.log(`\ndone. package at ${dir}/  ->  cd ${dir} && ./${binName}`);

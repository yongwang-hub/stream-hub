// 单窗口开发入口：构建前端 -> 前台启动 go run ./cmd/server。
// 后端直接读 web/dist（见 internal/webui.ResolveDir），不再往 server/dist 同步旧产物。
// 只占一个终端、日志按顺序输出、Ctrl+C 一次全退出。
// 用法：pnpm dev
import { execSync, spawn } from 'node:child_process';

console.log('building frontend (pnpm -C web build) ...');
execSync('pnpm -C web build', { stdio: 'inherit' });

console.log('\nstarting go run ./cmd/server ... (Ctrl+C to stop)\n');
const child = spawn('go', ['run', './cmd/server'], { stdio: 'inherit', shell: true });

child.on('exit', (code) => process.exit(code ?? 0));
for (const sig of ['SIGINT', 'SIGTERM']) {
  process.on(sig, () => child.kill(sig));
}

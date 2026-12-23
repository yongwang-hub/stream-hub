// Package webui 在运行时从磁盘提供前端构建产物 dist（独立部署形式）：
// 页面、API、SSE 由同一进程同源服务，但前端文件不编进二进制；
// 改前端只需替换与 exe 同级的 dist 目录，无需重新编译 Go。
package webui

import (
	"net/http"
	"os"
	"path/filepath"
)

// defaultDir 是前端产物目录，相对进程工作目录（即与 exe 同级）。
const defaultDir = "dist"

// ResolveDir 返回实际使用的前端产物目录，优先级：
//  1. STREAM_HUB_WEB_DIR（显式指定）
//  2. ./dist（发布包形态：dist 与 exe 同级）
//  3. ./web/dist（开发形态：在 server/ 下直接 go run，用 web/ 的最新构建）
//
// 避免目录迁移后遗留的旧 dist 挡住新前端，导致页面仍是旧版而 API 已是新版。
func ResolveDir() string {
	if v := os.Getenv("STREAM_HUB_WEB_DIR"); v != "" {
		return v
	}
	if _, err := os.Stat(filepath.Join(defaultDir, "index.html")); err == nil {
		return defaultDir
	}
	devDir := filepath.Join("web", "dist")
	if _, err := os.Stat(filepath.Join(devDir, "index.html")); err == nil {
		return devDir
	}
	return defaultDir
}

// Handler 返回静态文件服务：根路径由 http.FileServer 落到 index.html，
// /assets/ 提供带内容 hash 的资源。dist 目录不存在时请求会 404
// （独立部署形态：dist 必须和 exe 一起分发）。
func Handler() http.Handler {
	return http.FileServer(http.Dir(ResolveDir()))
}

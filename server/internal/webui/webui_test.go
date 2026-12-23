package webui

import (
	"os"
	"path/filepath"
	"testing"
)

func TestResolveDir(t *testing.T) {
	root := t.TempDir()
	for _, dir := range []string{"dist", filepath.Join("web", "dist")} {
		if err := os.MkdirAll(filepath.Join(root, dir), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(root, dir, "index.html"), []byte("ok"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Chdir(root)

	// 发布包形态：dist 与 exe 同级时优先。
	t.Setenv("STREAM_HUB_WEB_DIR", "")
	if got := ResolveDir(); got != "dist" {
		t.Fatalf("ResolveDir() = %q, want dist", got)
	}

	// 开发形态：没有同级 dist 时回退到 web/dist。
	if err := os.Remove(filepath.Join(root, "dist", "index.html")); err != nil {
		t.Fatal(err)
	}
	if got := ResolveDir(); got != filepath.Join("web", "dist") {
		t.Fatalf("ResolveDir() = %q, want web/dist", got)
	}

	// 显式环境变量最高优先级。
	t.Setenv("STREAM_HUB_WEB_DIR", "custom")
	if got := ResolveDir(); got != "custom" {
		t.Fatalf("ResolveDir() = %q, want custom", got)
	}
}

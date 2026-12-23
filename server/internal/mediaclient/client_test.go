package mediaclient

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestNewDisabled(t *testing.T) {
	if c := New("", "", time.Second); c != nil {
		t.Fatal("empty base URL should produce nil client")
	}
	if _, err := (*Client)(nil).Start(context.Background(), 1, "rtsp://x"); err != ErrDisabled {
		t.Fatalf("nil client expected ErrDisabled, got %v", err)
	}
}

func TestStartSendsTokenAndReturnsPlayURL(t *testing.T) {
	var gotAuth, gotBody string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/streams/start" || r.Method != http.MethodPost {
			t.Errorf("unexpected request: %s %s", r.Method, r.URL.Path)
		}
		gotAuth = r.Header.Get("Authorization")
		buf := make([]byte, 1024)
		n, _ := r.Body.Read(buf)
		gotBody = string(buf[:n])
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"stream_id":"cam-7","provider":"rtsp","play_url":"http://media/hls/cam-7/index.m3u8","state":"running"}`))
	}))
	defer srv.Close()

	c := New(srv.URL, "secret", 2*time.Second)
	res, err := c.Start(context.Background(), 7, "rtsp://cam/stream")
	if err != nil {
		t.Fatalf("Start: %v", err)
	}
	if res.PlayURL != "http://media/hls/cam-7/index.m3u8" || res.StreamID != "cam-7" {
		t.Fatalf("unexpected result: %+v", res)
	}
	if gotAuth != "Bearer secret" {
		t.Fatalf("missing token header: %q", gotAuth)
	}
	if !contains(gotBody, `"type":"rtsp"`) || !contains(gotBody, `rtsp://cam/stream`) {
		t.Fatalf("unexpected request body: %s", gotBody)
	}
}

func TestStartMapsNon2xxToError(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		http.Error(w, `{"error":"ffmpeg exited"}`, http.StatusBadRequest)
	}))
	defer srv.Close()

	c := New(srv.URL, "", time.Second)
	if _, err := c.Start(context.Background(), 1, "rtsp://x"); err == nil {
		t.Fatal("expected error for 400 response")
	}
}

func contains(s, sub string) bool {
	for i := 0; i+len(sub) <= len(s); i++ {
		if s[i:i+len(sub)] == sub {
			return true
		}
	}
	return false
}

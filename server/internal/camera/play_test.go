package camera

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/danielgtaylor/huma/v2"
	"github.com/danielgtaylor/huma/v2/adapters/humago"

	"stream-hub/internal/mediaclient"
)

func TestPlayForwardsRTSPToMediaAgent(t *testing.T) {
	var gotBody map[string]any
	media := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/streams/start" {
			t.Errorf("unexpected media path: %s", r.URL.Path)
		}
		if r.Header.Get("Authorization") != "Bearer test-token" {
			t.Errorf("missing media token: %q", r.Header.Get("Authorization"))
		}
		_ = json.NewDecoder(r.Body).Decode(&gotBody)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"stream_id":"cam-42","provider":"rtsp","play_url":"http://media/hls/cam-42/index.m3u8","state":"running","reused":false}`))
	}))
	defer media.Close()

	svc := NewService(NewMemStore())
	created, err := svc.Create(context.Background(), CameraInput{Name: "test", RTSPURL: "rtsp://camera/live"})
	if err != nil {
		t.Fatalf("create camera: %v", err)
	}

	h := NewHandler(svc)
	h.SetMediaClient(mediaclient.New(media.URL, "test-token", 2*time.Second))

	mux := http.NewServeMux()
	api := humago.New(mux, huma.DefaultConfig("test", "1"))
	h.RegisterHuma(api)

	req := httptest.NewRequest(http.MethodPost, "/cameras/"+itoa(created.ID)+"/play", nil)
	rec := httptest.NewRecorder()
	mux.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("play HTTP %d: %s", rec.Code, rec.Body.String())
	}
	var resp struct {
		Data PlayResult `json:"data"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &resp); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if resp.Data.PlayURL != "http://media/hls/cam-42/index.m3u8" {
		t.Fatalf("unexpected play_url: %q", resp.Data.PlayURL)
	}
	source, _ := gotBody["source"].(map[string]any)
	if source == nil || source["url"] != "rtsp://camera/live" || source["type"] != "rtsp" {
		t.Fatalf("unexpected forwarded source: %v", gotBody["source"])
	}
}

func TestPlayWithoutMediaClientReturns503(t *testing.T) {
	svc := NewService(NewMemStore())
	c, err := svc.Create(context.Background(), CameraInput{Name: "test", RTSPURL: "rtsp://camera/live"})
	if err != nil {
		t.Fatalf("create: %v", err)
	}

	h := NewHandler(svc) // 未注入 media client
	mux := http.NewServeMux()
	api := humago.New(mux, huma.DefaultConfig("test", "1"))
	h.RegisterHuma(api)

	rec := httptest.NewRecorder()
	mux.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/cameras/"+itoa(c.ID)+"/play", nil))
	if rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503, got %d: %s", rec.Code, rec.Body.String())
	}
}

func itoa(n int64) string {
	if n == 0 {
		return "0"
	}
	var buf [20]byte
	i := len(buf)
	for n > 0 {
		i--
		buf[i] = byte('0' + n%10)
		n /= 10
	}
	return string(buf[i:])
}

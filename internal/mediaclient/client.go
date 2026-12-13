// Package mediaclient 是 Go 业务层访问外部 media-agent 的薄客户端。
// 只传输 JSON 控制指令与 play_url，不代理任何音视频字节，也不引入任何 CGO/原生库。
package mediaclient

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
)

// ErrDisabled 表示未配置媒体代理地址；调用方应把它翻译成 503。
var ErrDisabled = errors.New("media service is not configured")

// Result 是 media-agent 的 start 响应。
type Result struct {
	StreamID string `json:"stream_id"`
	Provider string `json:"provider"`
	PlayURL  string `json:"play_url"`
	State    string `json:"state"`
	Reused   bool   `json:"reused"`
}

// Client 通过 HTTP 调用 media-agent。
type Client struct {
	baseURL string
	token   string
	timeout time.Duration
	http    *http.Client
}

// New 创建客户端。baseURL 为空时返回 nil，表示未启用。
func New(baseURL, token string, timeout time.Duration) *Client {
	if strings.TrimSpace(baseURL) == "" {
		return nil
	}
	if timeout <= 0 {
		timeout = 8 * time.Second
	}
	return &Client{
		baseURL: strings.TrimRight(baseURL, "/"),
		token:   token,
		timeout: timeout,
		http:    &http.Client{Timeout: timeout},
	}
}

type startRequest struct {
	StreamID string `json:"stream_id"`
	Source   struct {
		Type    string   `json:"type"`
		URL     string   `json:"url"`
		Options struct{} `json:"options"`
	} `json:"source"`
	Output struct {
		Protocol string `json:"protocol"`
	} `json:"output"`
}

// Start 请求 media-agent 为指定摄像机启动一路流，返回浏览器可直接访问的 play_url。
func (c *Client) Start(ctx context.Context, cameraID int64, rtspURL string) (Result, error) {
	if c == nil {
		return Result{}, ErrDisabled
	}
	var req startRequest
	req.StreamID = fmt.Sprintf("cam-%d", cameraID)
	req.Source.Type = "rtsp"
	req.Source.URL = rtspURL
	req.Output.Protocol = "hls"

	body, err := json.Marshal(req)
	if err != nil {
		return Result{}, fmt.Errorf("marshal media request: %w", err)
	}

	httpReq, err := http.NewRequestWithContext(ctx, http.MethodPost, c.baseURL+"/streams/start", bytes.NewReader(body))
	if err != nil {
		return Result{}, fmt.Errorf("build media request: %w", err)
	}
	httpReq.Header.Set("Content-Type", "application/json")
	if c.token != "" {
		httpReq.Header.Set("Authorization", "Bearer "+c.token)
	}

	resp, err := c.http.Do(httpReq)
	if err != nil {
		return Result{}, fmt.Errorf("call media service: %w", err)
	}
	defer resp.Body.Close()

	data, readErr := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		msg := strings.TrimSpace(string(data))
		if len(msg) > 300 {
			msg = msg[:300]
		}
		return Result{}, fmt.Errorf("media service returned %d: %s", resp.StatusCode, msg)
	}
	if readErr != nil {
		return Result{}, fmt.Errorf("read media response: %w", readErr)
	}
	var out Result
	if err := json.Unmarshal(data, &out); err != nil {
		return Result{}, fmt.Errorf("decode media response: %w", err)
	}
	if out.PlayURL == "" {
		return Result{}, errors.New("media service returned empty play_url")
	}
	return out, nil
}

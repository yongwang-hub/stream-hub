package camera

import (
	"context"
	"errors"
	"fmt"
	"net/http"

	"github.com/danielgtaylor/huma/v2"

	"stream-hub/internal/httpx"
	"stream-hub/internal/mediaclient"
	"stream-hub/internal/platform/auth"
	platformhttp "stream-hub/internal/platform/http"
)

// Handler 只负责 HTTP ⇄ Service 翻译，全部接口以 Huma code-first 声明。
type Handler struct {
	svc   *Service
	media *mediaclient.Client
}

// SetMediaClient 注入外部媒体代理客户端；nil 表示未启用，播放接口返回 503。
func (h *Handler) SetMediaClient(c *mediaclient.Client) { h.media = c }

func NewHandler(svc *Service) *Handler { return &Handler{svc: svc} }

type listCamerasInput struct {
	httpx.PageInput
	Keyword string `query:"keyword" doc:"设备名称 / RTSP 流地址关键字"`
	Enabled string `query:"enabled" doc:"启用状态（true/false）"`
}
type getCameraInput struct {
	ID int64 `path:"id" doc:"摄像机 ID" minimum:"1"`
}
type createCameraInput struct {
	Body CameraInput `json:"body"`
}
type updateCameraInput struct {
	ID   int64       `path:"id" doc:"摄像机 ID" minimum:"1"`
	Body CameraInput `json:"body"`
}
type deleteCameraInput struct {
	ID int64 `path:"id" doc:"摄像机 ID" minimum:"1"`
}
type playCameraInput struct {
	ID int64 `path:"id" doc:"摄像机 ID" minimum:"1"`
}

type previewCamerasInput struct {
	Keyword string `query:"keyword" doc:"设备名称 / RTSP 流地址关键字"`
}

type previewChannelList struct {
	Items []PreviewChannel `json:"items"`
	Total int              `json:"total"`
}

type previewOutput struct {
	Body httpx.Envelope[previewChannelList] `json:"body"`
}

type camerasOutput struct {
	Body httpx.Envelope[httpx.Page[Camera]] `json:"body"`
}
type cameraOutput struct {
	Body httpx.Envelope[Camera] `json:"body"`
}
type deleteResult struct {
	Deleted int64 `json:"deleted"`
}
type deleteOutput struct {
	Body httpx.Envelope[deleteResult] `json:"body"`
}

// PlayResult 返回给前端的播放信息；play_url 是浏览器直连 media-agent 的地址。
type PlayResult struct {
	PlayURL  string `json:"play_url"`
	Provider string `json:"provider"`
	StreamID string `json:"stream_id"`
	Reused   bool   `json:"reused"`
}
type playOutput struct {
	Body httpx.Envelope[PlayResult] `json:"body"`
}

func cameraHumaErr(err error) error {
	switch {
	case errors.Is(err, ErrNotFound):
		return huma.Error404NotFound("摄像机不存在")
	case errors.Is(err, ErrDuplicateEndpoint):
		return huma.Error409Conflict("该 RTSP 地址已被占用")
	default:
		var ve *ValidationError
		if errors.As(err, &ve) {
			return huma.Error400BadRequest(ve.Msg)
		}
		return huma.Error500InternalServerError("camera operation failed")
	}
}

// RegisterHuma 注册摄像机 CRUD：读只需登录态，写需要 camera:manage。
func (h *Handler) RegisterHuma(api huma.API) {
	tag := []string{"Cameras"}
	writeMeta := map[string]any{"permission": auth.PermCameraManage}

	huma.Register(api, huma.Operation{
		OperationID: "list-cameras", Method: http.MethodGet, Path: "/cameras",
		Summary: "摄像机列表", Tags: tag, Security: platformhttp.BearerSecurity(),
	}, func(ctx context.Context, in *listCamerasInput) (*camerasOutput, error) {
		p := in.PageInput.Normalize()
		var enabled *bool
		if in.Enabled == "true" || in.Enabled == "false" {
			v := in.Enabled == "true"
			enabled = &v
		}
		items, total, err := h.svc.List(ctx, p.Offset(), p.PageSize, Filter{
			Keyword: in.Keyword, Enabled: enabled,
		})
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		return &camerasOutput{Body: httpx.Envelope[httpx.Page[Camera]]{
			Code: httpx.CodeOK, Msg: "ok",
			Data: httpx.Page[Camera]{Items: items, Total: total, Page: p.Page, PageSize: p.PageSize},
		}}, nil
	})

	huma.Register(api, huma.Operation{
		OperationID: "get-camera", Method: http.MethodGet, Path: "/cameras/{id}",
		Summary: "摄像机详情", Tags: tag, Security: platformhttp.BearerSecurity(),
	}, func(ctx context.Context, in *getCameraInput) (*cameraOutput, error) {
		c, err := h.svc.Get(ctx, in.ID)
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		return &cameraOutput{Body: httpx.Envelope[Camera]{Code: httpx.CodeOK, Msg: "ok", Data: *c}}, nil
	})

	huma.Register(api, huma.Operation{
		OperationID: "preview-cameras", Method: http.MethodGet, Path: "/preview/cameras",
		Summary:     "实时预览设备列表",
		Description: "实时预览页左侧列表：一次返回全部摄像机（不分页），停用设备也会返回并带 enabled=false。",
		Tags:        []string{"Preview"}, Security: platformhttp.BearerSecurity(),
	}, func(ctx context.Context, in *previewCamerasInput) (*previewOutput, error) {
		items, err := h.svc.PreviewList(ctx, in.Keyword)
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		return &previewOutput{Body: httpx.Envelope[previewChannelList]{
			Code: httpx.CodeOK, Msg: "ok",
			Data: previewChannelList{Items: items, Total: len(items)},
		}}, nil
	})

	// 预览播放：查库拿 RTSP → 转发给独立媒体代理 → 返回浏览器直连的 HLS 地址。
	// 音视频字节不经过 Go；未配置 media_service.base_url 时返回 503。
	huma.Register(api, huma.Operation{
		OperationID: "play-camera", Method: http.MethodPost, Path: "/cameras/{id}/play",
		Summary:     "启动摄像机预览并返回播放地址",
		Description: "Go 只转发 RTSP 地址给外部媒体代理并返回 play_url；前端直接用该地址播放 HLS，不经过本服务。",
		Tags:        []string{"Preview"}, Security: platformhttp.BearerSecurity(),
	}, func(ctx context.Context, in *playCameraInput) (*playOutput, error) {
		if h.media == nil {
			return nil, huma.Error503ServiceUnavailable("media service is not configured (media_service.base_url is empty)")
		}
		c, err := h.svc.Get(ctx, in.ID)
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		res, err := h.media.Start(ctx, in.ID, c.RTSPURL)
		if err != nil {
			return nil, huma.Error502BadGateway(fmt.Sprintf("start stream failed: %v", err))
		}
		return &playOutput{Body: httpx.Envelope[PlayResult]{
			Code: httpx.CodeOK, Msg: "ok",
			Data: PlayResult{PlayURL: res.PlayURL, Provider: res.Provider, StreamID: res.StreamID, Reused: res.Reused},
		}}, nil
	})

	huma.Register(api, huma.Operation{
		OperationID: "create-camera", Method: http.MethodPost, Path: "/cameras",
		Summary: "新建摄像机", Tags: tag, Security: platformhttp.BearerSecurity(), Metadata: writeMeta,
	}, func(ctx context.Context, in *createCameraInput) (*cameraOutput, error) {
		c, err := h.svc.Create(ctx, in.Body)
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		return &cameraOutput{Body: httpx.Envelope[Camera]{Code: httpx.CodeOK, Msg: "ok", Data: *c}}, nil
	})

	huma.Register(api, huma.Operation{
		OperationID: "update-camera", Method: http.MethodPut, Path: "/cameras/{id}",
		Summary: "修改摄像机（局部更新）", Tags: tag, Security: platformhttp.BearerSecurity(), Metadata: writeMeta,
	}, func(ctx context.Context, in *updateCameraInput) (*cameraOutput, error) {
		c, err := h.svc.Update(ctx, in.ID, in.Body)
		if err != nil {
			return nil, cameraHumaErr(err)
		}
		return &cameraOutput{Body: httpx.Envelope[Camera]{Code: httpx.CodeOK, Msg: "ok", Data: *c}}, nil
	})

	huma.Register(api, huma.Operation{
		OperationID: "delete-camera", Method: http.MethodDelete, Path: "/cameras/{id}",
		Summary: "删除摄像机", Tags: tag, Security: platformhttp.BearerSecurity(), Metadata: writeMeta,
	}, func(ctx context.Context, in *deleteCameraInput) (*deleteOutput, error) {
		if err := h.svc.Delete(ctx, in.ID); err != nil {
			return nil, cameraHumaErr(err)
		}
		return &deleteOutput{Body: httpx.Envelope[deleteResult]{
			Code: httpx.CodeOK, Msg: "ok", Data: deleteResult{Deleted: in.ID},
		}}, nil
	})
}

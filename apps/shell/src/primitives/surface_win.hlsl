// Chassis Windows 原生液态玻璃着色器（DirectComposition + D3D11 + DXGI Desktop Duplication）。
// 与 `surface_model.rs::GlassUniforms` 逐字节对齐（总长 432 字节，16 字节对齐）。
// 设计取向：对齐 macOS Liquid Glass 的连续曲率圆角、柔和边缘折射、中性克制光泽，
// 与前端 `data-native-surface='liquid-glass'` 下的轻量叠加层协同工作，无彩色霓虹或硬边。

cbuffer GlassParams : register(b0)
{
    float2 WindowSize;      // 交换链物理像素尺寸
    float2 RoiOrigin;       // 窗口左上角在 ROI 背景纹理中的像素偏移
    float2 RoiSize;         // ROI 背景纹理像素尺寸
    float Scale;            // 当前窗口 DPI 缩放系数（1.0 = 96 DPI）
    float IsDark;           // 0.0 = 亮色主题，1.0 = 暗色主题
    uint RegionCount;       // 有效区域数（0..=12）
    uint HasBackdrop;       // 1 = ROI 纹理已有真实桌面帧，0 = 首帧到达前的纯净降级态
    float Spacing;          // 区域耦合间距（物理像素，预留）
    float _Pad0;
    float4 RegionRect[12];  // [left, top, right, bottom]（物理像素）
    float4 RegionMeta[12];  // [radius_px, alpha, clear_style(0/1), fill_window(0/1)]
};

Texture2D BackdropTex : register(t0);
SamplerState LinearClamp : register(s0);

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

// 全屏三角形（零顶点缓冲区）
VSOut VS(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

// 连续曲率圆角（四次超椭圆拼接，直线与拐角处 k = dk/ds = 0，匹配 macOS continuous curve）
float2 cornerProfile(float2 b, float r)
{
    r = clamp(r, 0.0, min(b.x, b.y));
    float reach = min(r * 1.6, min(b.x, b.y));
    float v = 1.0 - 0.2928932188134525 * r / max(reach, 1e-6);
    float v2 = v * v;
    float isCircle = (abs(b.x - b.y) < 0.25 && abs(r - b.x) < 0.25) ? 1.0 : 0.0;
    float a = isCircle > 0.5 ? 0.0 : max(0.02, (2.0 * v2 * v2 - v2) / max(1.0 - v2, 1e-6));
    return float2(reach, a);
}

// 边界附近精确隐式距离（用于高质量抗锯齿覆盖率）
float cornerEdge(float2 q, float2 profile)
{
    float r = profile.x;
    float a = profile.y;
    if (r <= 0.0 || min(q.x, q.y) <= 0.0)
        return max(q.x, q.y) - r;
    float2 v = q / r;
    float2 v2 = v * v;
    float2 den = a + (1.0 - a) * v2;
    float2 deriv = 2.0 * v * v2 * (2.0 * a + (1.0 - a) * v2) / (den * den);
    return (dot(v2 * v2 / den, float2(1.0, 1.0)) - 1.0) * r / max(length(deriv), 1e-6);
}

// 近似欧氏距离（用于内部折射深度与法线梯度）
float sdCorner(float2 q, float r, float a)
{
    if (min(q.x, q.y) <= 0.0)
        return max(q.x, q.y) - r;
    if (r <= 0.0)
        return length(q);
    float n = length(q);
    float2 v = float2(0.0, 0.0);
    float2 deriv = float2(0.0, 0.0);
    [unroll]
    for (int iter = 0; iter < 2; ++iter)
    {
        v = q / max(n, 1e-6);
        float2 v2 = v * v;
        float2 den = a + (1.0 - a) * v2;
        float2 f = v2 * v2 / den;
        deriv = 2.0 * v * v2 * (2.0 * a + (1.0 - a) * v2) / (den * den);
        n *= 1.0 + (f.x + f.y - 1.0) / max(dot(v, deriv), 1e-6);
    }
    return (n - r) * dot(v, deriv) / max(length(deriv), 1e-6);
}

float sdRoundRect(float2 p, float2 halfSize, float radius, bool exactEdge)
{
    float2 profile = cornerProfile(halfSize, radius);
    float2 q = abs(p) - halfSize + profile.x;
    return exactEdge ? cornerEdge(q, profile) : sdCorner(q, profile.x, profile.y);
}

float3 sampleBackdrop(float2 px, float lod)
{
    float2 uv = (px + RoiOrigin) / max(RoiSize, float2(1.0, 1.0));
    uv = clamp(uv, float2(0.0005, 0.0005), float2(0.9995, 0.9995));
    return BackdropTex.SampleLevel(LinearClamp, uv, lod).rgb;
}

// 9 点加权采样，抹平硬件 mipmap 盒状滤镜块感
float3 sampleBlurred(float2 px, float lod)
{
    float stepPx = exp2(lod) * 0.72;
    float d = stepPx * 0.70710678;
    float3 c = sampleBackdrop(px, lod) * 0.28;
    c += sampleBackdrop(px + float2(stepPx, 0.0), lod) * 0.11;
    c += sampleBackdrop(px - float2(stepPx, 0.0), lod) * 0.11;
    c += sampleBackdrop(px + float2(0.0, stepPx), lod) * 0.11;
    c += sampleBackdrop(px - float2(0.0, stepPx), lod) * 0.11;
    c += sampleBackdrop(px + float2(d, d), lod) * 0.07;
    c += sampleBackdrop(px + float2(-d, d), lod) * 0.07;
    c += sampleBackdrop(px + float2(d, -d), lod) * 0.07;
    c += sampleBackdrop(px + float2(-d, -d), lod) * 0.07;
    return c;
}

// 带轻微色散的锐利边缘折射采样
float3 sampleRefractedSharp(float2 px, float2 offset, float dispersion)
{
    float3 col;
    col.r = sampleBackdrop(px + offset * (1.0 + dispersion), 0.5).r;
    col.g = sampleBackdrop(px + offset, 0.5).g;
    col.b = sampleBackdrop(px + offset * (1.0 - dispersion), 0.5).b;
    return col;
}

float4 shadeRegion(float2 px, float4 rect, float4 meta)
{
    float radius = meta.x;
    float alpha = saturate(meta.y);
    float isClear = meta.z;
    float isFill = meta.w;

    if (alpha <= 0.001)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 halfSize = max((rect.zw - rect.xy) * 0.5, float2(1.0, 1.0));
    float2 center = (rect.xy + rect.zw) * 0.5;
    float r = min(radius, min(halfSize.x, halfSize.y));

    // 折叠态独立漂浮胶囊/圆钮在窗口留白内绘柔和投影；整窗展开态贴边不绘外投影
    float shadowRoom = (isFill > 0.5) ? 0.0 : clamp(min(rect.y, WindowSize.y - rect.w), 0.0, 8.0 * Scale);
    float pad = shadowRoom + 2.5;
    if (px.x < rect.x - pad || px.x > rect.z + pad || px.y < rect.y - pad || px.y > rect.w + pad)
        return float4(0.0, 0.0, 0.0, 0.0);

    float2 p = px - center;
    float d = sdRoundRect(p, halfSize, r, false);

    float shadowA = 0.0;
    if (d >= 0.0 && shadowRoom > 1.0)
    {
        float ds = sdRoundRect(p - float2(0.0, shadowRoom * 0.22), halfSize, r, false);
        float edgeFade = 1.0 - smoothstep(shadowRoom * 0.35, max(shadowRoom - 0.5, 1.0), d);
        float normDist = (max(ds, 0.0) * 0.72 + d * 0.28) / max(shadowRoom * 0.42, 1.0);
        float shadowStrength = lerp(0.16, 0.28, IsDark);
        shadowA = shadowStrength * exp(-normDist * (0.9 + 0.32 * normDist)) * edgeFade * alpha;
    }

    float edgeDist = d < -2.0 ? d : sdRoundRect(p, halfSize, r, true);
    // cornerEdge 在边界附近已归一化为物理像素距离，直接按 1px 带宽抗锯齿，避免动态分支内调用 fwidth
    float cov = d < -2.0 ? 1.0 : saturate(0.5 - edgeDist);
    if (cov <= 0.0)
        return float4(0.0, 0.0, 0.0, shadowA);

    float depth = max(-d, 0.0);
    float edgePx = lerp(15.0, 18.0, isFill) * Scale;
    float refractPx = lerp(10.5, 13.5, isClear) * Scale;
    float dispersion = lerp(0.032, 0.045, isClear);

    // 仅在边缘折射带内计算法线梯度，深处跳过 4 次额外 SDF 采样
    float2 normal = float2(0.0, 0.0);
    [branch]
    if (depth <= max(edgePx * 1.5, 2.0))
    {
        float e = 1.0;
        float2 g = float2(
            sdRoundRect(p + float2(e, 0.0), halfSize, r, false) - sdRoundRect(p - float2(e, 0.0), halfSize, r, false),
            sdRoundRect(p + float2(0.0, e), halfSize, r, false) - sdRoundRect(p - float2(0.0, e), halfSize, r, false)
        );
        float gl = length(g);
        normal = gl > 1e-5 ? (g / gl) : float2(0.0, 0.0);
    }

    // 圆形光学透镜边缘剖面：中心平滑、靠边折射递增
    float rimT = saturate(1.0 - depth / max(edgePx, 1.0));
    float lensProfile = 1.0 - sqrt(saturate(1.0 - rimT * rimT));
    float2 refractOff = -normal * refractPx * lensProfile;

    float3 tintRgb = lerp(float3(0.97, 0.975, 0.99), float3(0.11, 0.115, 0.135), IsDark);
    float3 col;

    if (HasBackdrop == 0)
    {
        col = tintRgb;
    }
    else
    {
        // 内部柔和毛玻璃 + 边缘保留折射细节，文字区保持清晰可读
        float blurLod = clamp(3.3 + log2(max(Scale, 1.0)) + isFill * 0.45 - isClear * 0.65, 2.6, 4.8);
        float3 frosted = sampleBlurred(px + refractOff * 0.55, blurLod);
        float3 sharp = sampleRefractedSharp(px, refractOff, dispersion);
        float rimSharpWeight = lensProfile * lerp(0.38, 0.56, isClear);
        col = lerp(frosted, sharp, rimSharpWeight);

        // macOS 风格轻度色彩活力提振，避免灰蒙蒙
        float luma = dot(col, float3(0.2126, 0.7152, 0.0722));
        float satBoost = lerp(1.14, 1.18, IsDark);
        float brightBoost = lerp(1.03, 1.02, IsDark);
        col = lerp(luma.xxx, col, satBoost) * brightBoost;

        // 与前端 `--cx-window-native`（~35%）及折叠态 `--sb-native-bg` 协同的克制中性底色混合
        float tintMix = lerp(
            lerp(0.24, 0.30, isFill),
            lerp(0.32, 0.38, isFill),
            IsDark
        ) * lerp(1.0, 0.72, isClear);
        col = lerp(col, tintRgb, tintMix);
    }

    // 顶部光学定向高光与细腻边缘发丝线
    float2 lightDir = normalize(float2(-0.22, -0.975));
    float lit = saturate(dot(normal, lightDir));
    float back = saturate(dot(normal, -lightDir));
    float highlight = lerp(0.55, 0.30, IsDark);

    float rimLine = 1.0 - smoothstep(0.0, 1.35 * Scale, depth);
    float innerGlow = saturate(1.0 - depth / max(edgePx * 1.35, 1.0));
    col += highlight * rimLine * (0.20 + 0.76 * lit + 0.26 * back);
    col += highlight * innerGlow * innerGlow * lit * 0.12;

    // 极轻的顶部漫反射柔光
    float vRatio = saturate(1.0 - (px.y - rect.y) / max(rect.w - rect.y, 1.0));
    col += highlight * 0.032 * vRatio * vRatio;

    // 暗色玻璃边缘轻微景深压暗（亮色背景自动衰减，杜绝发脏）
    float band = smoothstep(0.0, edgePx * 0.45, depth) * (1.0 - smoothstep(edgePx * 0.45, edgePx * 1.25, depth));
    float colLuma = dot(saturate(col), float3(0.2126, 0.7152, 0.0722));
    float shadeWeight = 0.024 * (1.0 - smoothstep(0.48, 0.86, colLuma));
    col *= 1.0 - shadeWeight * band * (1.0 - lit);

    float glassA = cov * alpha;
    float4 glass = float4(saturate(col) * glassA, glassA);
    return glass + (1.0 - cov) * float4(0.0, 0.0, 0.0, shadowA);
}

float4 PS(VSOut i) : SV_Target
{
    float2 px = i.uv * WindowSize;
    float4 acc = float4(0.0, 0.0, 0.0, 0.0);

    [loop]
    for (uint idx = 0; idx < RegionCount && idx < 12; ++idx)
    {
        float4 layer = shadeRegion(px, RegionRect[idx], RegionMeta[idx]);
        // 预乘 Alpha 自底向上叠加
        acc = layer + acc * (1.0 - layer.a);
    }

    return acc;
}

Texture2D image : register(t0);
Texture2D original : register(t1);
SamplerState smooth : register(s0);
cbuffer Data : register(b0)
{
    float4 rect;     // glass: x, y, width, height
    float4 shape;    // glass: radius, bevel, pixel density. blur: step x, step y, tap count. bg: dim in .w
    float4 screen;   // width, height, mip level, how far open (0 to 1)
};

cbuffer BlurKernel : register(b1)
{
    // Paired bilinear tap offsets (in texel steps) and normalized weights; tap 0 is center (offset 0).
    float4 k_offsets[4]; // up to 16 taps (covers sigma up to ~12)
    float4 k_weights[4];
};

float4 Full(uint id : SV_VertexID) : SV_Position
{
    return float4((id << 1 & 2) * 2.0 - 1, 1 - (id & 2) * 2.0, 0, 1);
}

float3 Grade(float3 c, float saturation, float gain, float lift)
{
    float grey = dot(c, float3(0.299, 0.587, 0.114));
    return saturate((grey + (c - grey) * saturation) * gain + lift / 255);
}

// 4x box downsample using 4 hardware bilinear taps (replaces full mipmap chain on `screen`).
float4 Downsample4x(float4 position : SV_Position) : SV_Target
{
    float2 uv = position.xy / screen.xy;
    float2 d = shape.xy; // (1 / full_width, 1 / full_height)
    float4 sum = image.SampleLevel(smooth, uv + float2(-d.x, -d.y), 0)
               + image.SampleLevel(smooth, uv + float2( d.x, -d.y), 0)
               + image.SampleLevel(smooth, uv + float2(-d.x,  d.y), 0)
               + image.SampleLevel(smooth, uv + float2( d.x,  d.y), 0);
    return sum * 0.25;
}

// Precomputed paired-bilinear Gaussian blur (~45% fewer texture fetches, zero per-pixel exp()).
float4 Blur(float4 position : SV_Position) : SV_Target
{
    float2 uv = position.xy / screen.xy;
    int taps = (int)shape.z;
    float4 sum = image.SampleLevel(smooth, uv, 0) * k_weights[0].x;
    for (int i = 1; i < taps; i++)
    {
        int v = i >> 2;
        int c = i & 3;
        float off = k_offsets[v][c];
        float w = k_weights[v][c];
        float2 delta = shape.xy * off;
        sum += (image.SampleLevel(smooth, uv + delta, 0) + image.SampleLevel(smooth, uv - delta, 0)) * w;
    }
    return sum;
}

float4 Background(float4 position : SV_Position) : SV_Target
{
    float3 c = image.SampleLevel(smooth, position.xy / screen.xy, 0).rgb;
    float3 before = original.Load(int3(position.xy, 0)).rgb;
    float3 out_c = lerp(before, Grade(c, 1.25, 0.76, 6), screen.w);
    // Optional dim overlay (#14000000 -> alpha ~0.07843) folded directly into background pass.
    out_c *= (1.0 - shape.w * screen.w);
    return float4(out_c, 1);
}

// A rounded slab of glass: the background bends and splits colour near the rim,
// and the rim catches light from the top left.
float4 Glass(float4 position : SV_Position) : SV_Target
{
    float2 size = rect.zw;
    float2 local = position.xy - rect.xy - size / 2;
    float radius = min(shape.x, min(size.x, size.y) / 2);
    float bevel = max(1, min(shape.y, min(size.x, size.y) / 2));
    float density = shape.z;

    float2 q = abs(local) - (size / 2 - radius);
    float d;
    float2 n;
    if (q.x > 0 && q.y > 0) { float len = length(q); d = len - radius; n = q / len; }
    else if (q.x > q.y) { d = q.x - radius; n = float2(1, 0); }
    else { d = q.y - radius; n = float2(0, 1); }
    n *= sign(local);

    float alpha = saturate(0.5 - d) * screen.w;
    float depth = max(0, -d);
    float edge = max(0, 1 - depth / bevel);
    float bend = edge * edge * edge * bevel * 1.5;
    float facing = abs(dot(n, float2(-0.6, -0.8)));
    float rim = exp(-depth / (1.1 * density)) * (0.12 + 0.62 * facing * facing * facing);
    float light = min(1, rim + edge * edge * (0.03 + 0.11 * facing));

    float3 c;
    c.r = Grade(image.SampleLevel(smooth, (position.xy + n * bend * 1.12) / screen.xy, 0).rgb, 1.6, 0.74, 30).r;
    c.g = Grade(image.SampleLevel(smooth, (position.xy + n * bend) / screen.xy, 0).rgb, 1.6, 0.74, 30).g;
    c.b = Grade(image.SampleLevel(smooth, (position.xy + n * bend * 0.88) / screen.xy, 0).rgb, 1.6, 0.74, 30).b;
    c += (1 - c) * light;
    return float4(c * alpha, alpha);
}

// Blits the cached full-screen UI texture over the backbuffer (clipped by viewport to active UI bounds).
float4 BlitUi(float4 position : SV_Position) : SV_Target
{
    return image.Load(int3(int2(position.xy), 0)) * screen.w;
}

// Samples a 4x4 block around each output pixel to detect any real desktop change between t0 and t1.
float4 Diff(float4 position : SV_Position) : SV_Target
{
    float2 cell = 1.0 / screen.xy;
    float2 base = (position.xy - 0.5) * cell;
    float m = 0;
    for (int dy = 0; dy < 4; dy++)
    {
        for (int dx = 0; dx < 4; dx++)
        {
            float2 uv = base + float2((dx + 0.5) * 0.25, (dy + 0.5) * 0.25) * cell;
            float3 a = image.SampleLevel(smooth, uv, 0).rgb;
            float3 b = original.SampleLevel(smooth, uv, 0).rgb;
            float3 d = abs(a - b);
            m = max(m, max(d.r, max(d.g, d.b)));
        }
    }
    return float4(m, m, m, 1);
}

// GPU reduction to detect whether an incoming DXGI capture texture is completely black.
float4 BlankCheck(float4 position : SV_Position) : SV_Target
{
    float2 cell = 1.0 / screen.xy;
    float2 base = (position.xy - 0.5) * cell;
    float m = 0;
    for (int dy = 0; dy < 4; dy++)
    {
        for (int dx = 0; dx < 4; dx++)
        {
            float2 uv = base + float2((dx + 0.5) * 0.25, (dy + 0.5) * 0.25) * cell;
            float3 a = image.SampleLevel(smooth, uv, 0).rgb;
            m = max(m, max(a.r, max(a.g, a.b)));
        }
    }
    return float4(m, m, m, 1);
}

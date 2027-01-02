// The eye the game did not draw this frame for, made from this frame (othereye.rs).
//
// 0. keep:    what the made eye saw behind the hands, from before they covered it.
// 1. guide:   the depth at the picture's own size, and where each point was in the made eye's own
//             last picture (from the game's motion, with the eye's shift taken out).
// 2. edges:   the soft edge of a near thing goes with the thing; what is next to it, whose
//             colour is mixed with it, is not used.
// 3. scatter: every point of the frame lands where the other eye sees it; the nearest stays.
// 4. fill:    the made picture where something landed.
// 5. holes:   where nothing did: the made eye's own last picture at the place that point had in it.
// 6. agree:   a hole's point that was filled from elsewhere than those around it takes their way, looked at wide;
// 7. mend:    and once more close by, and that is read from the last picture.
//
// Depth is reversed (near / distance): 0 is the sky.
//
// How step 1 picks the depth and the motion for a pixel (the surface its colour is of, never a mix
// over an edge), and how it places a point with the last picture's camera when the motion does not
// lead there, are adapted from larp-vr's pd_prepare.inl v0.9.31 (GPL-3.0,
// github.com/egaliTechnology/larp-vr). The rest is our own.

cbuffer C : register(b0) {
    uint2 active;        // the part of the depth and the motion that is drawn
    uint2 size;          // the picture
    float2 jitter;       // a point is in the depth at its place plus this (depth pixels)
    float2 old_jitter;   // the last picture's
    float2 motion_scale; // the motion's units to depth pixels
    float shift;         // pixels to the side for a point at the near plane
    uint flags;          // 1: there is a last picture, 2: the motion leads to it, 4: colours show what was used,
                         // 8: something was kept before,
                         // 16: what is kept fits the last picture's view,
                         // 32: the last picture is read with Catmull-Rom,
                         // 64: what shines is the made eye's own (`own_shine`)
    float4 old_right;    // the last picture's camera seen from the made eye's (rows; w: the way there)
    float4 old_up;
    float4 old_back;
    float2 extent;       // half the picture at 1 m
    float near_plane;
    float bar;           // the picture's black bar at each side, left out (pixels)
    float full;          // the picture's width with them
    float2 lens;         // how far off the middle the made eye's view is (parts of half the picture, right and up)
    float aside;         // pixels further to the side a far point is in it than in the frame, whose view is the
                         // other eye's (as `shift`, and always to the same side as it)
    float4 kept_right;   // the camera of what was kept seen from the last picture's (rows; w: the way there)
    float4 kept_up;
    float4 kept_back;
    float2 old_extent;   // the last picture's `extent` and `lens`
    float2 old_lens;
};

Texture2D<float>  depth     : register(t0);
Texture2D<float4> motion    : register(t1);
Texture2D<float4> color     : register(t2);
Texture2D<float4> old_color : register(t3);
Texture2D<float>  old_depth : register(t4);
Texture2D<float>  guide     : register(t5);
Texture2D<float2> way       : register(t6);
Texture2D<float>  shaped    : register(t7);
Texture2D<uint>   landed    : register(t8);
Texture2D<float4> kept_old  : register(t9);
Texture2D<float4> kept      : register(t10);
Texture2D<uint>   from_old  : register(t11);
Texture2D<uint>   agreed    : register(t12);

RWTexture2D<float>  out_guide  : register(u0);
RWTexture2D<float2> out_way    : register(u1);
RWTexture2D<float>  out_shaped : register(u2);
RWTexture2D<uint>   out_landed : register(u3);
RWTexture2D<float4> result     : register(u4);
RWTexture2D<float4> out_kept   : register(u5);
RWTexture2D<uint>   out_from   : register(u6);
RWTexture2D<uint>   out_agreed : register(u7);

SamplerState edge : register(s0);

float3 frame_px(int2 p) { return color.Load(int3(p.x + int(bar), p.y, 0)).rgb; }

int2 inside(int2 p) { return clamp(p, int2(0, 0), int2(size) - 1); }

// Of four depths in a row, the middle two are of one surface that goes on. A flat thing's depth
// changes evenly along a line however steep it is, and a step from one thing to another does not.
bool goes_to(float before, float a, float b, float after) {
    if (a < 0 || b < 0) return false;
    float by = b - a;
    if (abs(by) <= 0.03 * max(a, b)) return true;
    if (abs(by) > 0.3 * max(a, b)) return false;
    return (before >= 0 && abs(a - before - by) < 0.3 * abs(by)) || (after >= 0 && abs(after - b - by) < 0.3 * abs(by));
}

// How a still point of the made picture moved since the made eye's last one, from the cameras.
// `z` 0: only what the turn of the head did.
// `from` and `to`: the extent (xy) and the lens (zw) of the two pictures.
float2 between(float2 at, float z, float4 right, float4 up, float4 back, float4 from, float4 to) {
    float2 p = at + 0.5;
    float3 v = float3(((p / float2(size) * 2 - 1) * float2(1, -1) + from.zw) * from.xy, -1);
    float3 q = float3(dot(right.xyz, v), dot(up.xyz, v), dot(back.xyz, v));
    q += float3(right.w, up.w, back.w) * (z / near_plane);
    if (-q.z <= 0.1) return 0;
    return (0.5 + float2(0.5, -0.5) * (q.xy / -q.z / to.xy - to.zw)) * float2(size) - p;
}
float2 with_head(float2 at, float z) {
    return between(at, z, old_right, old_up, old_back, float4(extent, lens), float4(old_extent, old_lens));
}
// How many pixels to the side of its place in the frame a point is in the made picture.
float over(float z) { return aside + shift * z; }

// --- 1 ---

[numthreads(8, 8, 1)]
void guide_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    float2 ratio = float2(size) / float2(active);
    float2 at = (float2(id.xy) + 0.5) / ratio + jitter - 0.5;
    int2 base = int2(floor(at));
    float2 f = at - float2(base);
    int2 last = int2(active) - 1;
    int2 t[4];
    float z[4], w[4];
    float low = 1, high = 0, most = -1;
    int owner = 0;
    [unroll] for (int i = 0; i < 4; i++) {
        int2 o = int2(i & 1, i >> 1);
        t[i] = clamp(base + o, int2(0, 0), last);
        float2 k = lerp(1 - f, f, float2(o));
        w[i] = k.x * k.y;
        z[i] = saturate(depth.Load(int3(t[i], 0)));
        low = min(low, z[i]);
        high = max(high, z[i]);
        if (w[i] > most) { most = w[i]; owner = i; }
    }
    // At an edge: the surface this colour is of.
    [branch] if (high - low > max(1e-6, high * 0.02)) {
        float3 mine = frame_px(int2(id.xy));
        float best = 1e9;
        [unroll] for (int j = 0; j < 4; j++) {
            int2 c = inside(int2((float2(t[j]) + 0.5 - jitter) * ratio));
            float3 d = abs(frame_px(c) - mine);
            float score = dot(d, float3(0.25, 0.5, 0.25)) + 0.025 * (1 - w[j]);
            if (w[j] > 0 && score < best) { best = score; owner = j; }
        }
    }
    // A speck: a drop on a window or in the air writes a depth of its own, and the picture shows no
    // more than what is around it. Left as it is, it would be torn out of the window: it goes with
    // what is behind it. (A twig is as small, but has its own colour.)
    static const int2 RING[8] = {int2(-4, 0), int2(4, 0), int2(0, -4), int2(0, 4),
                                 int2(-3, -3), int2(3, -3), int2(-3, 3), int2(3, 3)};
    int farther = 0;
    [unroll] for (int r = 0; r < 8; r++) {
        farther += depth.Load(int3(clamp(t[owner] + RING[r], int2(0, 0), last), 0)) < z[owner] * 0.97 ? 1 : 0;
    }
    [branch] if (farther >= 4) {
        float3 mine = frame_px(int2(id.xy));
        int alike = 0;
        float beside = -1;
        int2 from = t[owner];
        [loop] for (int r = 0; r < 8; r++) {
            int2 c = clamp(t[owner] + RING[r], int2(0, 0), last);
            float cz = saturate(depth.Load(int3(c, 0)));
            if (cz >= z[owner] * 0.97) continue;
            float3 d = abs(frame_px(inside(int2((float2(c) + 0.5 - jitter) * ratio))) - mine);
            if (dot(d, float3(0.25, 0.5, 0.25)) > 0.06) continue;
            alike++;
            if (cz > beside) { beside = cz; from = c; }
        }
        if (alike >= 4) {
            t[owner] = from;
            z[owner] = beside;
            w[owner] = 1;
        }
    }
    float mine_z = z[owner];
    float4 total = 0;
    [unroll] for (int n = 0; n < 4; n++) {
        if (abs(z[n] - mine_z) > max(1e-6, mine_z * 0.02)) continue;
        // (The motion leads to the picture before, the other eye's: from there the eye's shift
        // is taken out again, and what is left is how the point moved for the made eye.)
        float2 m = motion.Load(int3(t[n], 0)).xy * motion_scale * ratio;
        if (!all(abs(m) < float2(size))) m = float2(over(z[n]), 0);
        total += float4(z[n], m.x - over(z[n]), m.y, 1) * w[n];
    }
    total /= max(total.w, 1e-6);
    if (!(flags & 2)) {
        // The last picture is older than the motion: as if the world stood still, and what is
        // nearer than a metre went with the head.
        total.yz = with_head(float2(float(id.x) + over(total.x), id.y), total.x < near_plane ? total.x : 0);
    }
    out_guide[id.xy] = total.x;
    out_way[id.xy] = clamp(total.yz, -16000.0, 16000.0);
}

// --- 2 ---

float4 around(int2 p, int2 corner) {
    return guide.GatherRed(edge, (float2(p) + float2(corner)) / float2(size));
}
float top(float4 v) { return max(max(v.x, v.y), max(v.z, v.w)); }

[numthreads(8, 8, 1)]
void edges_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int2 p = int2(id.xy);
    out_landed[id.xy] = 0;
    float z = guide.Load(int3(p, 0));
    float4 a = around(p, int2(0, 0)), b = around(p, int2(1, 0));
    float4 c = around(p, int2(0, 1)), d = around(p, int2(1, 1));
    float close = max(max(top(a), top(b)), max(top(c), top(d)));
    float4 low4 = min(min(a, b), min(c, d));
    float low = min(min(low4.x, low4.y), min(low4.z, low4.w));
    float o = z;
    if (close > z * 1.05 + 1e-5) {
        o = close;
    } else {
        float wide = top(around(p, int2(-1, -1)));
        wide = max(wide, top(around(p, int2(1, -1))));
        wide = max(wide, top(around(p, int2(2, -1))));
        wide = max(wide, top(around(p, int2(-1, 1))));
        wide = max(wide, top(around(p, int2(2, 1))));
        wide = max(wide, top(around(p, int2(-1, 2))));
        wide = max(wide, top(around(p, int2(1, 2))));
        wide = max(wide, top(around(p, int2(2, 2))));
        if (wide > z * 1.05 + 1e-5) { out_shaped[id.xy] = -1; return; }
    }
    // The last bit: at a near thing's edge.
    uint bits = asuint(o) & ~1u;
    if (low < o * 0.95 - 1e-5) bits |= 1u;
    out_shaped[id.xy] = asfloat(bits);
}

// --- 3 ---

// Depth in the high 20 bits (never 0), the column it came from in the low 12.
uint packed(float z, int x) { return (max(asuint(z) >> 10, 1u) << 12) | uint(x); }

[numthreads(8, 8, 1)]
void scatter_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int x = int(id.x), y = int(id.y);
    float z0 = shaped.Load(int3(x, y, 0));
    if (z0 < 0) return;
    float z1 = x + 1 < int(size.x) ? shaped.Load(int3(x + 1, y, 0)) : -1;
    float a = float(x) + over(z0);
    float before = x > 0 ? shaped.Load(int3(x - 1, y, 0)) : -1;
    float after = x + 2 < int(size.x) ? shaped.Load(int3(x + 2, y, 0)) : -1;
    if (!goes_to(before, z0, z1, after)) {
        // (The end of a side that is turned away is not seen either.)
        float older = x > 1 ? shaped.Load(int3(x - 2, y, 0)) : -1;
        if (goes_to(older, before, z0, z1) && 1 + shift * (z0 - before) < 0) return;
        int p = int(floor(a + 0.5));
        if (p >= 0 && p < int(size.x)) InterlockedMax(out_landed[int2(p, y)], packed(z0, x));
        return;
    }
    float b = float(x + 1) + over(z1);
    if (b < a) return; // the side turned away
    int from = max(int(ceil(a)), 0), to = min(min(int(floor(b)), from + 64), int(size.x) - 1);
    [loop] for (int q = from; q <= to; q++) {
        float t = b > a ? saturate((float(q) - a) / (b - a)) : 0;
        InterlockedMax(out_landed[int2(q, y)], packed(lerp(z0, z1, t), x));
    }
}

// --- 4 and 5 ---

// The depth of what landed at a point; below 0: nothing did.
float made_z(int2 p) {
    uint v = landed.Load(int3(p, 0));
    return v == 0 ? -1 : asfloat((v >> 12) << 10);
}

// How what landed at a point moved since the made eye's last picture.
float2 moved(int2 p) {
    int2 s = int2(landed.Load(int3(p, 0)) & 4095u, p.y);
    float z = shaped.Load(int3(s, 0));
    float2 m = way.Load(int3(s, 0));
    if (guide.Load(int3(s, 0)) < z * 0.97 - 1e-6) {
        // A soft edge given to the near thing beside it: that thing's.
        [unroll] for (int i = 0; i < 9; i++) {
            int2 q = inside(s + int2(i % 3, i / 3) - 1);
            if (guide.Load(int3(q, 0)) >= z * 0.999) m = way.Load(int3(q, 0));
        }
    }
    return m;
}

int2 old_texel(float2 p) {
    return clamp(int2(floor((p + 0.5) * float2(active) / float2(size) + old_jitter)), int2(0, 0), int2(active) - 1);
}
float old_z(float2 p) { return old_depth.Load(int3(old_texel(p), 0)); }
// The nearest and the farthest around a place of the last picture.
float2 old_range(float2 p) {
    int2 t = old_texel(p);
    float2 r = float2(1, 0);
    [unroll] for (int i = 0; i < 9; i++) {
        float z = old_depth.Load(int3(clamp(t + int2(i % 3, i / 3) - 1, int2(0, 0), int2(active) - 1), 0));
        r = float2(min(r.x, z), max(r.y, z));
    }
    return r;
}
// The same, and a ring wider: a soft edge or a thin twig reaches past its depth.
float2 old_wide(float2 p) {
    int2 t = old_texel(p);
    float2 r = old_range(p);
    [unroll] for (int i = 0; i < 8; i++) {
        int2 o = i < 4 ? int2(i & 1 ? 2 : -2, i & 2 ? 2 : -2) : (i < 6 ? int2(i & 1 ? 2 : -2, 0) : int2(0, i & 1 ? 2 : -2));
        float z = old_depth.Load(int3(clamp(t + o, int2(0, 0), int2(active) - 1), 0));
        r = float2(min(r.x, z), max(r.y, z));
    }
    return r;
}
bool in_old(float2 p) { return (flags & 1) && all(p >= 0) && all(p <= float2(size) - 1); }
float3 old_at(float2 p) { return old_color.SampleLevel(edge, (p + float2(0.5 + bar, 0.5)) / float2(full, size.y), 0).rgb; }

// The same for what is shown over many pixels and in every picture (near things that hardly moved, what
// is behind a hole): a place between pixels is read with Catmull-Rom (`fine_filter`), as a plain mix
// would make every second picture of the eye softer than the one the game drew for it. Five reads
// for the sixteen pixels, the corners left out (they weigh next to nothing).
float3 old_sharp(float2 p) {
    [branch] if (!(flags & 32)) return old_at(p);
    float2 texel = 1 / float2(full, size.y);
    float2 at = p + float2(0.5 + bar, 0.5);
    float2 base = floor(at - 0.5) + 0.5;
    float2 f = at - base;
    float2 before = f * (-0.5 + f * (1 - 0.5 * f));
    float2 second = f * (0.5 + f * (2 - 1.5 * f));
    float2 middle = 1 + f * f * (-2.5 + 1.5 * f) + second;
    float2 after = f * f * (-0.5 + 0.5 * f);
    float2 mid = (base + second / middle) * texel;
    float2 low = (base - 1) * texel, high = (base + 2) * texel;
    // (Not from the game's black bars.)
    low.x = max(low.x, (bar + 0.5) * texel.x);
    high.x = min(high.x, (full - bar - 0.5) * texel.x);
    float4 sum = float4(old_color.SampleLevel(edge, mid, 0).rgb, 1) * middle.x * middle.y;
    sum += float4(old_color.SampleLevel(edge, float2(low.x, mid.y), 0).rgb, 1) * before.x * middle.y;
    sum += float4(old_color.SampleLevel(edge, float2(high.x, mid.y), 0).rgb, 1) * after.x * middle.y;
    sum += float4(old_color.SampleLevel(edge, float2(mid.x, low.y), 0).rgb, 1) * middle.x * before.y;
    sum += float4(old_color.SampleLevel(edge, float2(mid.x, high.y), 0).rgb, 1) * middle.x * after.y;
    // (Kept within the four pixels around: no halo beside an edge.)
    int2 t = int2(base);
    int2 last = int2(int(full), int(size.y)) - 1;
    float3 a = old_color.Load(int3(clamp(t, int2(0, 0), last), 0)).rgb;
    float3 b = old_color.Load(int3(clamp(t + int2(1, 0), int2(0, 0), last), 0)).rgb;
    float3 c = old_color.Load(int3(clamp(t + int2(0, 1), int2(0, 0), last), 0)).rgb;
    float3 d = old_color.Load(int3(clamp(t + int2(1, 1), int2(0, 0), last), 0)).rgb;
    return clamp(sum.rgb / sum.a, min(min(a, b), min(c, d)), max(max(a, b), max(c, d)));
}

// Whether a near thing goes on, in the last picture, from its edge (`from`, as far as `z`) to `to`:
// its hidden side can lie much farther than its edge (a gun held up to the eye), but the way there
// has no step, and what is behind it has one. `floor_z`: what is behind; `step`: how much of its
// depth it keeps from one place to the next.
bool goes_on(float2 from, float2 to, float z, float floor_z, float step) {
    float len = length(to - from);
    int steps = clamp(int(ceil(len * 0.5)), 1, 24);
    float now = z;
    [loop] for (int i = 1; i <= steps; i++) {
        float2 r = old_range(lerp(from, to, float(i) / float(steps)));
        // (Something nearer yet in front of it: not its own side.)
        float next = r.y;
        if (next > now * 1.15 && next > z * 1.15) return false;
        if (next < now * step || next <= floor_z) return false;
        now = min(next, z);
    }
    return true;
}

// --- 0 ---

// What this eye saw behind the hands and what they hold, kept from before they covered it: the
// colour, and the depth in alpha (below 0: never seen). Neither the frame nor the last picture
// shows what a fast hand uncovers.

int2 kept_size() { return int2(size); }

// What is kept at a place of its picture; one colour, not a mix with where nothing was.
// (0.5.173) Every pixel, and read between them with Catmull-Rom, within the four around: it is read and
// written again in every picture while the hand is before it, and with half of them and a plain mix the
// ground that an arm uncovered came out as a flat strip beside it.
float4 kept_there(Texture2D<float4> from, float2 p) {
    int2 last = kept_size() - 1;
    float4 own = from.Load(int3(clamp(int2(floor(p + 0.5)), int2(0, 0), last), 0));
    int2 base = int2(floor(p));
    float2 f = p - float2(base);
    float4 x = float4(f.x * (-0.5 + f.x * (1 - 0.5 * f.x)), 1 + f.x * f.x * (-2.5 + 1.5 * f.x),
                      f.x * (0.5 + f.x * (2 - 1.5 * f.x)), f.x * f.x * (-0.5 + 0.5 * f.x));
    float4 y = float4(f.y * (-0.5 + f.y * (1 - 0.5 * f.y)), 1 + f.y * f.y * (-2.5 + 1.5 * f.y),
                      f.y * (0.5 + f.y * (2 - 1.5 * f.y)), f.y * f.y * (-0.5 + 0.5 * f.y));
    float4 sum = 0, fine = 0;
    float3 least = 1e6, most = -1e6;
    [unroll] for (int i = 0; i < 16; i++) {
        int2 o = int2(i & 3, i >> 2);
        float4 v = from.Load(int3(clamp(base + o - 1, int2(0, 0), last), 0));
        if (v.a < 0 || abs(v.a - own.a) > 0.1 * own.a + 1e-5) continue;
        fine += float4(v.rgb, 1) * x[o.x] * y[o.y];
        if (any(o < 1) || any(o > 2)) continue;
        float2 k = lerp(1 - f, f, float2(o - 1));
        sum += float4(v.rgb, 1) * k.x * k.y;
        least = min(least, v.rgb);
        most = max(most, v.rgb);
    }
    if (own.a < 0 || sum.a <= 0) return own;
    // (Some of the sixteen are of something else: the plain mix.)
    bool whole = abs(fine.a - 1) < 1e-3 && sum.a > 0.999;
    return float4(whole ? clamp(fine.rgb, least, most) : sum.rgb / sum.a, own.a);
}

[numthreads(8, 8, 1)]
void keep_cs(uint3 id : SV_DispatchThreadID) {
    if (any(int2(id.xy) >= kept_size())) return;
    float2 p = float2(id.xy);
    // (Not beside them either: their edge is soft, and a fast one leaves a trail.)
    float close = old_wide(p).y;
    float2 unit = float2(size) / float2(active);
    static const int2 ROUND[8] = {int2(-5, 0), int2(5, 0), int2(0, -5), int2(0, 5),
                                  int2(-4, -4), int2(4, -4), int2(-4, 4), int2(4, 4)};
    [unroll] for (int i = 0; i < 8; i++) {
        close = max(close, old_z(p + float2(ROUND[i]) * unit));
    }
    if (close <= near_plane / 0.8) {
        out_kept[id.xy] = float4(old_at(p), old_z(p));
        return;
    }
    float4 got = -1, last = -1;
    [branch] if (flags & 8) {
        float z = 0;
        [loop] for (int k = 0; k < 5; k++) {
            float2 o = p + between(p, z, kept_right, kept_up, kept_back, float4(old_extent, old_lens), float4(old_extent, old_lens));
            if (any(o < -0.5) || any(o > float2(size) - 0.5)) break;
            float4 was = kept_there(kept_old, o);
            if (was.a < 0) break;
            if (abs(was.a - z) <= 0.02 * z + 1e-6) { got = was; break; }
            // (At an edge it goes from one thing to the other and back: the nearer one, then.)
            if (k == 4) got = was.a > last.a ? was : last;
            last = was;
            z = was.a;
        }
    }
    out_kept[id.xy] = got;
}

// How many points of the made picture lie between a point of the frame and the ones beside it (1: as
// it was). At a slant they can be too far apart to be joined, and still be of one thing.
float drawn_out(int s, int y) {
    float z = shaped.Load(int3(s, y, 0));
    float most = 1;
    [unroll] for (int i = -1; i <= 1; i += 2) {
        float beside = s + i >= 0 && s + i < int(size.x) ? guide.Load(int3(s + i, y, 0)) : -1;
        if (beside > 0 && min(z, beside) > 0.75 * max(z, beside)) most = max(most, 1 + shift * (beside - z) * i);
    }
    return most;
}

// The first point to a side where something landed; -1: none.
int side_of(int2 p, int dir) {
    static const int STEPS[20] = {1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 160, 256, 448, 700, 950, 1250, 1600};
    int before = 0;
    [loop] for (int i = 0; i < 20; i++) {
        int x = p.x + dir * STEPS[i];
        // (The last look is at the border.)
        bool out_of = x < 0 || x >= int(size.x);
        int far = out_of ? (dir > 0 ? int(size.x) - 1 - p.x : p.x) : STEPS[i];
        if (far <= before) return -1;
        if (made_z(int2(p.x + dir * far, p.y)) >= 0) {
            int lo = before, hi = far;
            [loop] for (int k = 0; k < 8 && hi - lo > 1; k++) {
                int mid = (lo + hi) / 2;
                if (made_z(int2(p.x + dir * mid, p.y)) >= 0) hi = mid; else lo = mid;
            }
            return p.x + dir * hi;
        }
        if (out_of) return -1;
        before = far;
    }
    return -1;
}

// The same, less near the middle of a side than at its edge: a thing is made of flat pieces, and from
// one to the next the slant jumps.
float drawn_out_around(int s, int y) {
    static const int2 AROUND[12] = {int2(-34, 0), int2(34, 0), int2(-10, 0), int2(10, 0), int2(-20, -12), int2(20, 12),
                                    int2(-20, 12), int2(20, -12), int2(0, -10), int2(0, 10), int2(-8, -28), int2(8, 28)};
    float z = shaped.Load(int3(s, y, 0));
    float2 sum = float2(smoothstep(1.2, 2.2, drawn_out(s, y)), 1);
    [loop] for (int i = 0; i < 12; i++) {
        if (i == 4 && sum.x <= 0) return 0;
        int2 c = int2(s, y) + AROUND[i];
        if (any(c < 0) || any(c >= int2(size)) || abs(shaped.Load(int3(c, 0)) - z) > 0.15 * z) continue;
        sum += float2(smoothstep(1.2, 2.2, drawn_out(c.x, c.y)), 1);
    }
    return smoothstep(0.1, 0.9, sum.x / sum.y);
}

// (A thing that passes by is not as far at both its ends.)
bool as_same(float2 a, float2 b) { return all(abs(a - b) < 1.5 + 0.05 * max(length(a), length(b))); }

// How what is behind a hole moved, from its far side (`from`; `dir`: away from the hole). One point
// alone can be a spoke of a wheel that turns, or a speck: what most of it there did.
float2 moved_behind(int2 from, int dir) {
    static const int2 BESIDE[20] = {int2(24, -40), int2(90, 0), int2(24, 40), int2(160, -20), int2(50, -90), int2(50, 90), int2(240, 30),
                                    int2(120, 60), int2(120, -60), int2(6, -140), int2(6, 140), int2(320, 0), int2(200, -110), int2(200, 110),
                                    int2(60, 20), int2(60, -20), int2(400, 40), int2(300, -60), int2(12, 80), int2(12, -80)};
    float2 own = moved(from);
    float z = made_z(from);
    // (The world, that stands still: its own way is right. And a car is not told by the ground.)
    if (as_same(own, with_head(float2(from), z))) return own;
    float2 all_of[20];
    int count = 0, alike = 0, still = 0;
    [loop] for (int i = 0; i < 20; i++) {
        if (i == 4 && alike >= 3) return own;
        int2 c = from + BESIDE[i] * int2(dir, 1);
        if (any(c < 0) || any(c >= int2(size))) continue;
        float cz = made_z(c);
        if (abs(cz - z) > 0.15 * z) continue;
        float2 m = moved(c);
        if (as_same(m, with_head(float2(c), cz))) { still++; continue; }
        all_of[count++] = m;
        if (as_same(m, own)) alike++;
    }
    // (Nothing there moved like it, and more stood still: the way of the hand, that was before it.)
    if (alike == 0 && still >= 4 && still > count) return with_head(float2(from), z);
    int most = alike;
    float2 best = own;
    [loop] for (int k = 0; k < count; k++) {
        int same = 0;
        [loop] for (int j = 0; j < count; j++) same += as_same(all_of[k], all_of[j]) ? 1 : 0;
        if (same - 1 > max(most, 2 * alike)) { most = same - 1; best = all_of[k]; }
    }
    return best;
}

// The frame's colour at a place between two points of a line.
float3 frame_at(int2 p) {
    uint v = landed.Load(int3(p, 0));
    int x = int(v & 4095u), last = int(size.x) - 1;
    float z0 = shaped.Load(int3(x, p.y, 0)), z1 = x < last ? shaped.Load(int3(x + 1, p.y, 0)) : -1;
    float3 c0 = frame_px(int2(x, p.y));
    float before = x > 0 ? shaped.Load(int3(x - 1, p.y, 0)) : -1;
    float after = x + 2 <= last ? shaped.Load(int3(x + 2, p.y, 0)) : -1;
    if (!goes_to(before, z0, z1, after)) return c0;
    float a = over(z0), b = 1 + over(z1);
    float t = b > a ? saturate((float(p.x - x) - a) / (b - a)) : 0;
    float3 c1 = frame_px(int2(min(x + 1, last), p.y));
    float3 d0 = frame_px(int2(max(x - 1, 0), p.y));
    float3 d1 = frame_px(int2(min(x + 2, last), p.y));
    // (Catmull-Rom, kept within the four: a plain mix would leave the made eye softer.)
    float3 c = c0 + 0.5 * t * (c1 - d0 + t * (2 * d0 - 5 * c0 + 4 * c1 - d1 + t * (3 * (c0 - c1) + d1 - d0)));
    return clamp(c, min(min(c0, c1), min(d0, d1)), max(max(c0, c1), max(d0, d1)));
}

// (0.5.170) What a small hole beside something far off can be filled with (see `fill_cs`).
static float3 least_of = -1e6, most_of = 1e6;

float4 show(float3 c, float3 mark) {
    c = clamp(c, least_of, most_of);
    return float4((flags & 4) ? lerp(c, mark, 0.7) : c, 1);
}

// A part of what is held near, that moved as another part of it at `cz` did by itself (`its`): each part goes
// by its own distance, and how far this one was, only the last picture knows. The place there (below 0: none).
float2 held_part(float2 pf, float2 its, float cz) {
    float d = cz;
    [loop] for (int i = 0; i < 6; i++) {
        float2 q = pf + with_head(pf, d) + its * (d / cz);
        if (!in_old(q)) break;
        float there = old_z(q);
        // (Nor the floor behind somebody's legs.)
        if (there < max(near_plane / 1.5, cz * 0.7)) break;
        if (abs(there - d) <= 0.02 * d) return q;
        d = there;
    }
    return -1;
}

// How what the frame shows at a point (`c`) moved by itself since the made eye's last picture, and how far
// it is (z; 0: it stood still, or is too far to matter).
float3 by_itself(int2 c) {
    float cz = guide.Load(int3(c, 0));
    if (cz < near_plane / 12) return 0;
    float2 still = with_head(float2(float(c.x) + over(cz), c.y), cz);
    float2 its = way.Load(int3(c, 0)) - still;
    return all(abs(its) < 1.5 + 0.05 * length(still)) ? 0 : float3(its, cz);
}

// A thing this far at this column of the made picture is past the frame's border: that the frame does
// not show it says nothing.
bool past_border(int x, float z) {
    float at = float(x) - over(z);
    return at < 0 || at > size.x - 1.0;
}

// Can a thing this far be at this point of the made picture? The frame would show it, if nothing nearer
// was before it there.
bool could_be(int2 p, float z) {
    float at = float(p.x) - over(z);
    if (at < 0 || at > size.x - 1.0) return true;
    int x = int(round(at)), last = int(size.x) - 1;
    float most = max(guide.Load(int3(x, p.y, 0)),
                     max(guide.Load(int3(max(x - 2, 0), p.y, 0)), guide.Load(int3(min(x + 2, last), p.y, 0))));
    return most > z * 0.85;
}

// The hand and what it holds, that went far and turned: each part went its own way, and what the frame
// does not show of it (a gun's rail behind the thumb) goes on from a part close to it that it does show,
// with no step between them in the last picture. The place there (below 0: none).
static const int2 CLOSE[14] = {int2(0, -3), int2(0, 3), int2(0, -8), int2(0, 8), int2(0, -16), int2(0, 16), int2(0, -28),
                               int2(0, 28), int2(0, -44), int2(0, 44), int2(-8, 0), int2(8, 0), int2(-24, 0), int2(24, 0)};
float2 carried(int2 p, float floor_z) {
    float2 found = -1;
    [loop] for (int i = 0; i < 14 && found.x < 0; i++) {
        int2 c = p + CLOSE[i];
        if (any(c < 0) || any(c >= int2(size))) continue;
        float cz = made_z(c);
        if (cz < near_plane / 1.5 || cz < floor_z) continue;
        float2 m = moved(c), turn = with_head(float2(p), 0);
        if (all(abs(m - turn) <= 12) || all(abs(m) <= 12)) continue;
        float2 o = float2(p) + m;
        if (!in_old(o)) continue;
        float there = old_z(o);
        if (abs(there - cz) < 0.15 * cz && could_be(p, there) && goes_on(float2(c) + m, o, cz, max(floor_z, cz * 0.7), 0.9)) found = o;
    }
    return found;
}

// The hand and what it holds, that moved and that the frame's border cuts: how all of it that the frame shows
// near there went, by how far each bit is (of one thing that does not bend: nearer, farther). One row's
// bit alone, as far off as the arm, says too little of a gun's stock much nearer than that.
// xy: what all of it went, zw: and that much more for each depth; false: it hardly moved, or there is none.
bool held_ways(int2 p, int rim, out float4 went) {
    static const int IN[6] = {3, 60, 140, 260, 420, 640};
    static const int UP[9] = {0, -60, 60, -140, 140, -260, 260, -420, 420};
    went = 0;
    float3 sum = 0;  // (weights; times the depth; times its square)
    float4 ways = 0; // (the ways; times the depth)
    int count = 0;
    [loop] for (int i = 0; i < 54; i++) {
        int2 c = int2(rim + (rim == 0 ? 1 : -1) * IN[i % 6], p.y + UP[i / 6]);
        if (c.y < 0 || c.y >= int(size.y)) continue;
        float z = guide.Load(int3(c, 0));
        if (z < near_plane / 1.5) continue;
        float2 m = way.Load(int3(c, 0)) - with_head(float2(float(c.x) + over(z), c.y), 0);
        float off = float(UP[i / 6]) / 150;
        float w = z * z / (near_plane * near_plane) / (1 + off * off);
        sum += float3(1, z, z * z) * w;
        ways += float4(m, m * z) * w;
        count++;
    }
    if (count < 5) return false;
    float most = sum.x * 1.02; // (rather none of the first, when they are all as far)
    float by = most * sum.z - sum.y * sum.y;
    went = float4(ways.xy * sum.z - ways.zw * sum.y, ways.zw * most - ways.xy * sum.y) / max(by, 1e-12);
    return any(abs(ways.xy / sum.x) > 12);
}

// The place in the last picture of what goes past the frame's border at a point, the nearest that fits
// (below 0: nothing of it is there now).
float2 held_past(float2 pf, float4 went) {
    float2 turn = with_head(pf, 0);
    float high = min(1, near_plane / 0.05), low = near_plane / 1.5;
    float before = high;
    [loop] for (int i = 1; i <= 40; i++) {
        // (As many looks for each part of the distance.)
        float d = high * pow(low / high, float(i) / 40);
        float2 q = pf + turn + went.xy + went.zw * d;
        float there = in_old(q) ? old_z(q) : 0;
        if (there >= d && there <= before * 1.1) {
            [loop] for (int k = 0; k < 3; k++) {
                float2 finer = pf + turn + went.xy + went.zw * there;
                if (!in_old(finer)) break;
                float again = old_z(finer);
                if (abs(again - there) > 0.1 * there) break;
                q = finer;
                there = again;
            }
            if (past_border(int(pf.x), there)) return q;
        }
        before = d;
    }
    return -1;
}

// (0.5.178) How smooth what the frame shows at a point is, 1 to 0: ground, water, glass, a car's side. Along a
// line over a flat thing the depth (near / distance) changes evenly, however steep it is. At a thing's edge
// one side will do. (Not leaves, grass or hair, which move a little by themselves and have no shine to look at.)
float smooth_at(int2 c) {
    float z = guide.Load(int3(c, 0)), off = 0;
    int k = max(4, int(size.x) / 480);
    [loop] for (int i = 0; i < 2; i++) {
        int2 by = i == 0 ? int2(k, 0) : int2(0, k);
        float a = guide.Load(int3(inside(c - by), 0)), b = guide.Load(int3(inside(c + by), 0));
        float a2 = guide.Load(int3(inside(c - 2 * by), 0)), b2 = guide.Load(int3(inside(c + 2 * by), 0));
        off = max(off, min(abs(a + b - 2 * z), min(abs(2 * a - a2 - z), abs(2 * b - b2 - z))));
    }
    return 1 - smoothstep(0.003, 0.006, off / max(z, 1e-6));
}

// (0.5.178) Whether a colour this eye had at a point can be something that shines there, 1 to 0. What shines is
// farther than the surface, so the frame has it in the same row, between where it has the surface and where
// it would have what is without end far. A light or a shadow that came or went since is not there: that
// one is as the frame shows it, or one eye would have it later than the other.
float can_shine(int2 p, float z, float3 c) {
    float3 least = 1e6, most = -1e6;
    [loop] for (int i = 0; i <= 8; i++) {
        float3 there = frame_px(inside(int2(int(round(float(p.x) - over(z * float(i) / 8))), p.y)));
        least = min(least, there);
        most = max(most, there);
    }
    float3 out_by = max(least - c, c - most);
    return 1 - smoothstep(0.02, 0.07, max(out_by.r, max(out_by.g, out_by.b)));
}

// (0.5.180) How much what landed at a point stirs, 0 to 1: leaves and twigs in the wind move each its own way
// since the last picture; a post or a wall stands, and the parts of a car that goes by move alike.
float stirs(int2 p, float z) {
    static const int2 BESIDE[8] = {int2(0, 6), int2(0, -6), int2(6, 0), int2(-6, 0), int2(0, 12), int2(0, -12), int2(12, 0), int2(-12, 0)};
    float to_4k = 3840 / float(size.x);
    float2 off = moved(p) - with_head(float2(p), z);
    float by = smoothstep(0.15, 0.4, length(off) * to_4k);
    [branch] if (by <= 0) return 0;
    int alike = 0;
    [loop] for (int i = 0; i < 8; i++) {
        int2 c = inside(p + int2(float2(BESIDE[i]) / to_4k));
        float cz = made_z(c);
        if (abs(cz - z) > 0.03 * z) continue;
        float2 d = moved(c) - with_head(float2(c), cz) - off;
        alike += length(d) * to_4k < 0.1 + 0.02 * length(off) * to_4k ? 1 : 0;
    }
    return alike >= 3 ? 0 : by;
}

// The frame's colour at a place between its pixels.
float3 frame_mid(float2 p) {
    p = clamp(p, 0, float2(size) - 1);
    return color.SampleLevel(edge, (p + float2(0.5 + bar, 0.5)) / float2(full, size.y), 0).rgb;
}

// (0.5.182) The soft edge of a thing that goes by, a car: this eye's last picture has it mixed with what was
// behind it then, a thread of another colour round all of it in every second picture. So the frame's own edge,
// where the thing is for this eye, with what is behind it here in place of what is behind it there.
// `s`: the frame's point; rgb, and how much of it to take (a: 0 where hardly anything went on behind it).
float4 edge_now(int2 p, int2 s, float z, float2 m) {
    static const int2 RING[8] = {int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1)};
    float unit = max(1, float(size.x) / 3840);
    int reach = int(round(4 * unit));
    float2 to = 0;
    [loop] for (int i = 0; i < 8; i++) {
        float there = guide.Load(int3(inside(s + RING[i] * (i < 4 ? reach : reach * 3 / 4)), 0));
        if (there < z * 0.95 - 1e-5) to += normalize(float2(RING[i]));
    }
    // (Nothing farther beside it after all: a thing that goes by is as the frame has it.)
    float2 at = float2(float(p.x) - over(z), p.y);
    float3 here = frame_mid(at);
    float4 alone = float4(here, smoothstep(1, 2.5, length(m - with_head(float2(p), z)) / unit));
    if (dot(to, to) < 0.01) return alone;
    to = normalize(to);
    int2 out_s = inside(s + int2(round(to * reach)));
    float out_z = guide.Load(int3(out_s, 0));
    if (out_z >= z * 0.95 - 1e-5) return alone;
    float2 behind = way.Load(int3(out_s, 0));
    // (Only beside what moves by itself: what stands still is as good from this eye's last picture.)
    float by_itself = max(length(m - with_head(float2(p), z)), length(behind - with_head(float2(float(out_s.x) + over(out_z), out_s.y), out_z)));
    float weight = smoothstep(1, 2.5, min(by_itself, length(m - behind)) / unit);
    [branch] if (weight <= 0) return 0;
    float3 beyond = frame_mid(at + to * reach);
    // The thing's own colour there, a dark trim's too: of what is a little farther in, what explains best what is seen.
    float best = 1e6, covered = 1;
    float3 within = here;
    [loop] for (int k = 1; k <= 3; k++) {
        float2 i_at = at - to * k * unit;
        float in_z = guide.Load(int3(inside(int2(round(i_at))), 0));
        if (in_z < z * 0.95 || in_z > z * 1.05 + 1e-5) continue;
        float3 it = frame_mid(i_at), by = it - beyond;
        float part = saturate(dot(here - beyond, by) / max(dot(by, by), 1e-4));
        float off = length(here - beyond - by * part) + 0.01 * k;
        if (off >= best) continue;
        best = off;
        within = it;
        // (A grey car on a grey road: their colours do not tell which of them this is. The depth does.)
        float solid = guide.Load(int3(s, 0)) >= z * 0.95 ? 1 : 0;
        covered = lerp(solid, part, smoothstep(0.05, 0.15, length(by)));
    }
    if (best > 1e5) return float4(here, weight);
    // (A pixel and more inside of where the depth ends it is the thing's alone, whatever its colours.)
    int in_by = 0;
    [loop] for (int j = 0; j < 4; j++) {
        if (guide.Load(int3(inside(s + int2(round(to * j * unit))), 0)) < z * 0.95) break;
        in_by = j + 1;
    }
    covered = max(covered, saturate((in_by - 1) / 1.5));
    // What is behind it for this eye: where it landed, or as this eye had it; else as in the frame.
    float3 behind_it = beyond;
    int2 c = p;
    float cz = -1;
    [loop] for (int n = 1; n <= reach + 1 && !(cz >= 0 && cz < z * 0.95); n++) {
        c = inside(p + int2(round(to * n)));
        cz = made_z(c);
    }
    [branch] if (cz >= 0 && cz < z * 0.95) behind_it = frame_at(c);
    else {
        float2 q = float2(c) + behind;
        if (in_old(q) && old_wide(q).y <= max(out_z * 1.06 + 1e-5, (out_z + z) * 0.5)) behind_it = old_at(q);
    }
    // (What is neither, a car's dark trim, stays; a little of it is only what is behind, that is not plain.)
    float neither = in_by > 2 ? 1 : smoothstep(0.3, 0.6, length(here - lerp(beyond, within, covered)) / (length(within - beyond) + 0.02));
    return float4(lerp(lerp(behind_it, within, covered), here, neither), weight);
}

// Made into two passes, with HOLES (where nothing landed) and without it: the many points where
// something did are not slowed down by what only the others need. (The whole of it in the pass itself,
// not in a function they share: the Windows compiler loses a `return` out of two loops there.)
#ifdef HOLES
static const bool hole = true;
#else
static const bool hole = false;
#endif
// (No [branch] on an `if` that this settles: that compiler gives it to the ones inside, twice then.)

// (0.5.183) The outer half of a passing thing's soft edge: it reaches a pixel or two past where the depth says the
// thing ends, and cut off there its outline is stairs. So what was made for a point just outside gets as much of
// the thing over it as the frame has there, where the thing is for this eye.
float3 soft_outside(int2 p, float z, float3 under) {
    static const int2 RING[8] = {int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1)};
    // (Most points have nothing nearer around them: four looks say so.)
    static const int2 CORNER[4] = {int2(-1, -1), int2(2, -1), int2(-1, 2), int2(2, 2)};
    uint most = 0;
    [unroll] for (int g = 0; g < 4; g++) {
        uint4 v = landed.GatherRed(edge, (float2(p) + float2(CORNER[g])) / float2(size));
        most = max(most, max(max(v.x, v.y), max(v.z, v.w)));
    }
    if (asfloat((most >> 12) << 10) <= max(z, 0) * 1.05 + 1e-5) return under;
    float unit = max(1, float(size.x) / 3840);
    float cz = -1, far = 0;
    int2 c = p;
    float2 to = 0;
    [loop] for (int n = 1; n <= 3 && cz < 0; n++) {
        [loop] for (int i = 0; i < 8; i++) {
            int2 o = inside(p + RING[i] * n);
            float oz = made_z(o);
            if (oz <= max(z, 0) * 1.05 + 1e-5 || oz >= near_plane / 1.5 || (cz >= 0 && oz < cz * 0.95)) continue;
            if (cz < 0 || oz > cz * 1.05) { to = 0; c = o; cz = oz; far = n; }
            to -= normalize(float2(RING[i]));
        }
    }
    if (cz < 0 || dot(to, to) < 0.01) return under;
    to = normalize(to);
    float2 at = float2(float(p.x) - over(cz), p.y);
    // What is there in the frame behind it, and that it moved otherwise.
    int2 out_s = inside(int2(round(at + to * 3 * unit)));
    float out_z = guide.Load(int3(out_s, 0));
    if (out_z >= cz * 0.95 - 1e-5) return under;
    float2 m = moved(c), behind = way.Load(int3(out_s, 0));
    float by_itself = max(length(m - with_head(float2(c), cz)), length(behind - with_head(float2(float(out_s.x) + over(out_z), out_s.y), out_z)));
    float weight = smoothstep(1, 2.5, min(by_itself, length(m - behind)) / unit);
    [branch] if (weight <= 0) return under;
    float3 here = frame_mid(at), beyond = frame_mid(at + to * 3 * unit);
    // The thing's own colour just there: the one that explains best what is seen.
    float best = 1e6, much = 0;
    float3 own = 0;
    [loop] for (int k = 0; k < 3; k++) {
        float2 i_at = at - to * (far + 0.5 + k) * unit;
        float iz = guide.Load(int3(inside(int2(round(i_at))), 0));
        if (iz < cz * 0.95 || iz > cz * 1.05 + 1e-5) continue;
        float3 it = frame_mid(i_at), by = it - beyond;
        float part = saturate(dot(here - beyond, by) / max(dot(by, by), 1e-4));
        float off = length(here - beyond - by * part) + 0.01 * k;
        if (off >= best) continue;
        best = off;
        own = it;
        much = part * smoothstep(0.03, 0.1, length(by)) * (1 - smoothstep(0.3, 0.7, off / (length(by) + 0.02)));
    }
    return lerp(under, own, much * weight * (far > 2 ? 0.5 : 1));
}

// (0.5.184) Where in the last picture that was taken from (the next two passes ask for it).
static float2 took_from = 1e5;
float3 old_sharp_told(float2 q) { took_from = q; return old_sharp(q); }
// A crack in one thing, mixed of both its sides: when it goes by, nobody around it knows better. (One that stands
// still this eye had whole.)
float3 both_sides(int2 p) {
    float2 by = moved(p) - with_head(float2(p), max(made_z(p), 0));
    took_from = length(by) * 3840 > 1.5 * float(size.x) ? 2e5 : 1e5;
    return frame_at(p);
}
float3 old_at_told(float2 q) { took_from = q; return old_at(q); }
// The way from a point to where it was taken from in the last picture, in a hole.
static const uint NO_HOLE = 0xffffffff, NO_WAY = 0xfffffffe;
uint way_packed(float2 by) { return f32tof16(by.x) | (f32tof16(by.y) << 16); }
float2 way_there(uint v) { return float2(f16tof32(v & 0xffff), f16tof32(v >> 16)); }

static float4 made;
void fill(int2 p, float z) {
    float2 pf = float2(p);
    int width = int(size.x);
    // The made eye sees more of this side of near things than the frame does: they are looked
    // for the other way.
    int dir = shift > 0 ? 1 : -1;
    float3 beside_it = 0;
    int toward = p.x, away = p.x;
    int far_x = -1, other_x = -1;
    float far_z = z;
    bool crack = false;
    if (hole) {
        toward = side_of(p, dir);
        away = side_of(p, -dir);
        far_x = toward;
        if (away >= 0) {
            if (toward < 0) far_x = away;
            else if (made_z(int2(away, p.y)) <= made_z(int2(toward, p.y))) { far_x = away; other_x = toward; }
            else other_x = away;
        }
        far_z = far_x >= 0 ? made_z(int2(far_x, p.y)) : 0;
    // (0.5.182) Just above or below a thing's edge (a car's roof): a row or two of what is behind it is left
    // out (step 2), all along it, and what is at the far ends of that row says nothing of it. What is behind is
    // in the next row: as it moved, if this eye saw it, or as it is there.
#ifdef HOLES
    int2 next = -1;
    float next_z = -1, thing_z = -1;
    int rows = max(3, 3 * int(size.x) / 3840);
    bool wide_gap = toward < 0 || away < 0 || abs(toward - away) * 160 > width;
    [loop] for (int g = 1; wide_gap && g <= rows && next.x < 0; g++) {
        [loop] for (int side = -1; side <= 1; side += 2) {
            int2 c = int2(p.x, p.y + side * g);
            if (c.y < 0 || c.y >= int(size.y)) continue;
            float cz = made_z(c);
            if (cz < 0) continue;
            float oz = -1;
            int2 thing = c;
            [loop] for (int h = 1; h <= rows && oz < 0; h++) {
                thing = inside(int2(p.x, p.y - side * h));
                oz = made_z(thing);
            }
            if (next.x >= 0 || oz <= cz * 1.05 + 1e-5 || oz >= near_plane / 1.5) continue;
            // (What stands still: this eye had it all, edge and what is behind.)
            float2 goes = moved(c), thing_goes = moved(thing);
            float by_itself = max(length(goes - with_head(float2(c), cz)), length(thing_goes - with_head(float2(thing), oz)));
            if (min(by_itself, length(goes - thing_goes)) * 3840 < 1.5 * float(size.x)) continue;
            // (From a little farther on: just beside the edge its colour and its way can be the near thing's.)
            int2 on = inside(c + int2(0, side * 2));
            next = abs(made_z(on) - cz) < 0.05 * cz + 1e-5 ? on : c;
            next_z = cz;
            thing_z = oz;
        }
    }
    [branch] if (next.x >= 0) {
        float2 o = pf + moved(next);
        if (in_old(o) && old_wide(o).y <= max(next_z * 1.06 + 1e-5, (next_z + thing_z) * 0.5)) made = show(old_sharp_told(o), float3(0.5, 0, 0));
        else made = show(frame_at(next), float3(1, 0, 0));
        return;
    }
#endif
        // A crack in one thing: what is at both sides of it (below, if it is not a near thing's side).
        crack = other_x >= 0 && abs(toward - away) <= 4
             && abs(made_z(int2(other_x, p.y)) - far_z) <= 0.1 * far_z + 1e-5;
        // (0.5.170) A few pixels beside something far off, a leaf or a twig in the wind: it is not to the pixel
        // where the motion leads in the last picture, and bits of leaves were found where only sky can be,
        // as dark specks that went from one eye to the other. So what is found there is kept within the
        // colours of what is behind, just beside the hole.
        [branch] if (!crack && other_x >= 0 && abs(toward - away) * 480 <= width
                     && abs(shift) * made_z(int2(other_x, p.y)) * 480 < width) {
            int off = far_x > p.x ? 1 : -1;
            least_of = 1e6;
            most_of = -1e6;
            float n = 0;
            [loop] for (int i = 0; i < 12; i++) {
                int2 c = int2(far_x + off * (i % 4), p.y + i / 4 - 1);
                if (any(c < 0) || any(c >= int2(size))) continue;
                float cz = made_z(c);
                if (cz < 0 || cz > far_z * 1.1 + 1e-5) continue;
                float3 there = frame_px(int2(int(landed.Load(int3(c, 0)) & 4095u), c.y));
                least_of = min(least_of, there);
                most_of = max(most_of, there);
                beside_it += there;
                n++;
            }
            int2 near = int2(other_x, p.y);
            float still = 1 - stirs(near, made_z(near));
            least_of -= still;
            most_of += still;
            if (n > 0 && still < 0.5) beside_it /= n; else beside_it = -1;
        }
    }

    // What is at both sides of the hole moved as one (all of it stood still, or it is one thing):
    // then so did what is in it, and this eye's last picture has it. (Something as far as neither
    // may be a third thing, that moves: `as_one` waits for that to be looked at.)
    float far_limit = 0;
    bool as_one = false;
    float2 sides = -1;
    float3 mark = 0;
    float2 behind_way = hole && !crack && far_x >= 0 ? moved_behind(int2(far_x, p.y), far_x > p.x ? 1 : -1) : 0;
    if (hole && !crack && other_x >= 0 && (flags & 1)) {
        float other_z = made_z(int2(other_x, p.y));
        float2 a = behind_way, b = moved(int2(other_x, p.y));
        float2 o = pf + a;
        // (Nearer than both sides: something that was before it then, and is not now.)
        if (all(abs(a - b) < 1.5) && in_old(o)) {
            float d = old_z(o);
            if (abs(d - far_z) < 0.04 * far_z + 1e-5 || abs(d - other_z) < 0.04 * other_z) {
                sides = o;
                mark = float3(0, 0.6, 0.6);
            }
            // (Farther than an arm reaches, that is somebody or something who stood there; if they walked
            // away, `gone` says so.)
            as_one = d < max(other_z, near_plane / 1.5) || past_border(p.x, d);
        }
        // (For what stood still, below: how near it can be. The near side, if it moved by itself,
        // is not a part of that.)
        bool world = all(abs(b - with_head(float2(other_x, p.y), other_z)) < 1.5);
        far_limit = other_z * (world ? 1.15 : 0.8);
        // The near side moved by itself (a car that comes out from behind the gun): as much of it as
        // this eye saw reaches as far as its own way says, over what was behind it then.
        [branch] if (!world && sides.x < 0) {
            float2 m = moved_behind(int2(other_x, p.y), other_x > p.x ? 1 : -1);
            // The hand and what it holds, that went far: each part's way goes with its own distance (a
            // torch behind a finger went less far than the finger). The nearest one that fits.
            // (Not the seat of a car that turns: it turns with the head.)
            float2 turn = with_head(pf, 0);
            bool went = other_z > near_plane / 1.5 && any(abs(m - turn) > 12) && any(abs(m) > 12);
            [branch] if (went) {
                float2 slope = (m - turn) / other_z;
                float from = other_z * 1.1, to = max(other_z * 0.45, far_z * 1.05 + 1e-5);
                int steps = clamp(int(length(slope) * (from - to) * 0.5), 4, 32);
                float by = (from - to) / float(steps);
                float2 found = -1;
                [loop] for (int i = 0; i <= steps && found.x < 0; i++) {
                    float d = from - by * i;
                    float2 o = pf + turn + slope * d;
                    float there = old_z(o);
                    if (!in_old(o) || abs(there - d) > max(by, 0.015 * d)) continue;
                    o = pf + turn + slope * there;
                    if (in_old(o) && abs(old_z(o) - there) <= 0.03 * there && could_be(p, there)) found = o;
                }
                [branch] if (found.x >= 0) {
                    made = show(old_at_told(found), float3(0.6, 0, 1));
                    return;
                }
            }
            float2 its = pf + m;
            if (!went && in_old(its)) {
                float d = old_z(its);
                float floor_z = far_z * 1.05 + 1e-5;
                if (d > max(floor_z, other_z * 0.7) && d < other_z * 1.3
                    && goes_on(float2(other_x, p.y) + m, its, other_z, floor_z, 0.8)) {
                    sides = its;
                    mark = float3(1, 0.6, 0.8);
                }
            }
        }
    }

    [branch] if (hole && sides.x >= 0) {
        // (A part of the gun can be before that, that the frame does not show in all of this row.)
        float2 its = carried(p, max(far_z * 1.12, near_plane / 1.5));
        if (its.x >= 0) {
            sides = its;
            mark = float3(1, 0.3, 0.6);
        }
        made = show(old_sharp_told(sides), mark);
        return;
    }

    // The hand and what it holds, moving, cut by the frame's border: all of what the frame shows of it says
    // how it went, and so whether a part of it is here now, or near. If none is, no piece of it is to be
    // drawn. (Only that: where there is one, its own row's way is the better one, and leaves no step.)
    bool none_held = false;
    int cut = shift > 0 ? 0 : width - 1;
    [branch] if (hole && !crack && (flags & 1) && aside == 0 && past_border(p.x, 1)) {
        // (Only for what is at the face, as a gun's stock: an arm in a car leaves the door there, as near as
        // itself, and nothing says which of the two was seen.)
        float2 as_row = pf + way.Load(int3(cut, p.y, 0)), stood = pf + with_head(pf, 0);
        float close = max(in_old(as_row) ? old_z(as_row) : 0, in_old(stood) ? old_z(stood) : 0);
        float4 went;
        if (close > near_plane / 0.17 && held_ways(p, cut, went)) {
            static const float2 NEARBY[5] = {{0, 0}, {-8, 0}, {8, 0}, {0, -8}, {0, 8}};
            none_held = true;
            [loop] for (int k = 0; k < 5 && none_held; k++) none_held = held_past(pf + NEARBY[k], went).x < 0;
        }
    }

    // A near thing that the frame's border cuts goes on past it, and this eye sees more of it: moved
    // as what the border cut of it, in this row or in one above or below. (Asked first of the last
    // picture, that has none of it for most points.)
    int rim = shift > 0 ? 0 : width - 1;
    [branch] if ((flags & 1) && !none_held && past_border(p.x, 1)) {
        float2 at = pf + with_head(pf, 0);
        float any_near = max(old_z(at), max(max(old_z(at + float2(64, 0)), old_z(at - float2(64, 0))),
                                            max(old_z(at + float2(0, 64)), old_z(at - float2(0, 64)))));
        // (What an arm reaches: the floor by the player's feet is not much farther than that.)
        float least = max(near_plane / 0.8, (far_x < 0 ? 0 : far_z) * 1.12);
        [branch] if (any_near > least) {
            static const int ROWS[11] = {0, -24, 24, -72, 72, -160, 160, -320, 320, -640, 640};
            [loop] for (int i = 0; i < 11; i++) {
                int y = p.y + ROWS[i];
                if (y < 0 || y >= int(size.y)) continue;
                float rim_z = shaped.Load(int3(rim, y, 0));
                if (rim_z <= least) {
                    // (The arm itself goes on there, and `behind_way` is its way.)
                    if (i == 0 && rim_z > near_plane / 0.8) break;
                    continue;
                }
                float2 m = way.Load(int3(rim, y, 0));
                [branch] if (i > 0 || guide.Load(int3(rim, y, 0)) < rim_z * 0.97) {
                    // Past the thing's end at the border: as it moved there, and on as that changed
                    // along it. (A row picked by its distance alone would leave a step.)
                    int end = y, past = p.y;
                    [loop] for (int k = 0; k < 10 && abs(past - end) > 1; k++) {
                        int mid = (past + end) / 2;
                        if (shaped.Load(int3(rim, mid, 0)) > max(least, rim_z * 0.3)) end = mid; else past = mid;
                    }
                    int back = p.y > y ? -1 : 1;
                    if (i == 0 && guide.Load(int3(inside(int2(rim, y - 3)), 0)) > rim_z * 0.9) back = -1;
                    // (Not its soft edge, that has the motion of what is behind.)
                    int2 one = inside(int2(rim, end + back * 3)), two = inside(int2(rim, end + back * 35));
                    float one_z = guide.Load(int3(one, 0)), two_z = guide.Load(int3(two, 0));
                    if (one_z > max(least, rim_z * 0.3)) {
                        m = way.Load(int3(one, 0));
                        if (abs(two_z - one_z) < 0.1 * one_z && two.y != one.y) {
                            float2 by = (m - way.Load(int3(two, 0))) / float(one.y - two.y);
                            if (all(abs(by) < 0.5)) m += by * clamp(p.y - one.y, -200, 200);
                        }
                    }
                }
                float2 q = pf + m;
                float d = in_old(q) ? old_z(q) : 0;
                // (Not what hangs on it.)
                if (d > rim_z * 4) continue;
                if (d > least && past_border(p.x, d)) {
                    // (0.5.121) Nearer than what the border cuts: it went farther than that.
                    bool another = false;
                    if (aside != 0 && rim_z > near_plane / 1.5) {
                        float2 its = m - with_head(float2(float(rim) + over(rim_z), y), rim_z);
                        float2 part = held_part(pf, its, rim_z);
                        if (part.x >= 0 && past_border(p.x, old_z(part))) q = part;
                        // (0.5.122) Another thing at another distance, a knee that stands still under an arm
                        // that moves: the arm's way says nothing of it. Asked below.
                        else another = hole && (d < rim_z * 0.7 || d > rim_z * 1.5);
                    }
                    if (!another) {
                        made = show(old_at_told(q), hole ? float3(0, 0.5, 1) : float3(1, 1, 0));
                        return;
                    }
                }
                break;
            }
        }
    }

    // Where the frame's view ends and this eye's goes on (`lens_view`): however far, nothing there is in
    // the frame. This eye's own last picture had it, where the cameras say; what is within reach went with
    // the head's turn alone (as for a last picture that the motion does not lead to).
    [branch] if (hole && (flags & 1) && aside != 0 && past_border(p.x, 0)) {
        float2 o = pf + with_head(pf, 0), last = -1;
        float z = 0, last_z = -1;
        bool found = false;
        [loop] for (int k = 0; k < 5 && in_old(o); k++) {
            float there = old_z(o);
            found = there > near_plane || abs(there - z) <= 0.02 * z + 1e-6;
            if (found) break;
            // (At an edge it goes from one thing to the other and back: the nearer one, then.)
            if (k == 4) {
                if (last_z > there) o = last;
                found = true;
                break;
            }
            last = o;
            last_z = there;
            z = there;
            o = pf + with_head(pf, z);
        }
        // (0.5.120) Somebody or something that moves by itself, cut by the frame's border: the rest of it is
        // here, and went as what the frame shows of it, in this row or in one above or below.
        static const int BY[13] = {0, -12, 12, -32, 32, -72, 72, -140, 140, -260, 260, -420, 420};
        float gone_z = -1;
        float2 gone_by = 0;
        [loop] for (int i = 0; i < 26; i++) {
            // (At the border itself first, then a little inside: a thin arm.)
            int2 c = int2(rim + (rim == 0 ? 1 : -1) * (i < 13 ? 3 : 40), p.y + BY[i % 13]);
            if (c.y < 0 || c.y >= int(size.y)) continue;
            float3 went = by_itself(c);
            if (went.z <= 0) continue;
            // (0.5.124) From far above or below, only what is as tall there as the rows that are not looked at:
            // a foot would be found from some rows and not from the ones beside them, in bands. (No `continue`
            // here: Windows' software card then makes another picture.)
            bool tall_there = true;
            [branch] if (i % 13 >= 5) {
                int tall = abs(BY[i % 13]) / 4;
                float2 ends = float2(by_itself(int2(c.x, max(c.y - tall, 0))).z,
                                     by_itself(int2(c.x, min(c.y + tall, int(size.y) - 1))).z);
                if (any(ends <= 0) || any(abs(ends - went.z) > 0.4 * went.z)) tall_there = false;
            }
            float2 its = went.xy;
            float cz = went.z;
            // (0.5.121) Between two parts of somebody, a thigh and a shin, that went each its own way: between both.
            [branch] if (i % 13 > 0) {
                [loop] for (int k = i % 13 + 1; k < 13; k++) {
                    int y = p.y + BY[k];
                    if ((BY[k] > 0) == (BY[i % 13] > 0) || y < 0 || y >= int(size.y)) continue;
                    float3 beyond = by_itself(int2(c.x, y));
                    if (abs(beyond.z - cz) > 0.2 * cz) continue;
                    float part = abs(float(BY[i % 13])) / float(abs(BY[i % 13]) + abs(BY[k]));
                    its = lerp(its, beyond.xy, part);
                    cz = lerp(cz, beyond.z, part);
                    break;
                }
            }
            float2 q = pf + with_head(pf, cz) + its;
            // (What is within reach has parts at other distances: they went by their own.)
            [branch] if (cz > near_plane / 1.5) {
                float2 part = held_part(pf, its, cz);
                if (part.x >= 0 && tall_there) {
                    made = show(old_sharp_told(part), float3(0.6, 1, 0.2));
                    return;
                }
                // (Before a car behind it, that moved too.)
                if (gone_z <= near_plane / 1.5) { gone_z = cz; gone_by = its; }
                continue;
            }
            if (!in_old(q)) continue;
            float there = old_z(q);
            if (abs(there - cz) > 0.15 * cz) {
                if (gone_z < 0) { gone_z = cz; gone_by = its; }
                continue;
            }
            float2 finer = pf + with_head(pf, there) + its * (there / cz);
            if (in_old(finer) && abs(old_z(finer) - there) < 0.05 * there) q = finer;
            made = show(old_sharp_told(q), float3(0.6, 1, 0.2));
            return;
        }
        // It was at this place then, and has gone on: what is behind it, from just beside where it was.
        bool held_gone = gone_z > near_plane / 1.5;
        [branch] if (found && gone_z > 0 && (held_gone ? old_z(o) > max(near_plane / 1.5, gone_z * 0.7) : abs(old_z(o) - gone_z) < 0.15 * gone_z)) {
            [loop] for (int i = 2; i <= 8; i++) {
                float2 q = o + gone_by * (i * 0.5);
                if (!in_old(q)) break;
                if (old_wide(q).y < 0.85 * (held_gone ? old_z(o) : gone_z)) {
                    made = show(old_at_told(q), float3(0.9, 0.9, 0.2));
                    return;
                }
            }
        }
        if (found) {
            made = show(old_sharp_told(o), float3(0.2, 0.4, 1));
            return;
        }
        // (The head's turn brings in what neither picture has: the edge of this eye's own, drawn out. What
        // follows would put a piece of something near the border there.)
        o = pf + with_head(pf, 0);
        if (any(o < 0) || any(o > float2(size) - 1)) {
            made = show(old_at_told(clamp(o, 0, float2(size) - 1)), float3(0.4, 0.4, 0.4));
            return;
        }
    }

    // A near thing just beside: is this a part of it that the frame does not show?
    float near_z = -1;
    float2 near_way = 0;
    [branch] if (toward >= 0 && !none_held && (flags & 1)) {
        static const int NEAR[16] = {1, 3, 6, 9, 16, 24, 36, 48, 68, 96, 160, 240, 360, 520, 760, 1100};
        // (A gun's stock at the face lies hundreds of pixels to the side of its place in the frame, and
        // hides that much of the arm behind it: that far only where this eye had something within reach.)
        int reach = 11;
        float2 stood_at = pf + with_head(pf, 0);
        if (in_old(stood_at) && old_z(stood_at) > max(near_plane / 1.5, far_z * 1.12)) reach = 16;
        // (In a hole: what is within reach of the hand first. A crack in the ground beside a gun is as
        // much of the gun's side as the ground there.)
        int before = -1;
#ifdef HOLES
        [loop]
#endif
        for (int look = hole ? 0 : 1; look < 2; look++) {
            // (Within an arm's reach before anything else: between the gun and what is far there can be a
            // truck, whose edge is a step too.)
            float need = max(far_z * 1.05, near_plane / 1.2);
            float less = max(far_z * 1.05, hole ? (look == 1 ? 0.0005 : 1) : 0.01);
            int found = -1, other = -1;
            [loop] for (int i = hole ? -1 : 0; i < reach; i++) {
                int x = toward + dir * (i < 0 ? 0 : NEAR[max(i, 0)]);
                if (x < 0 || x >= width) break;
                float there = made_z(int2(x, p.y));
                // (No farther from its edge than it is moved to the side: there it hides nothing from the frame.)
                if (i >= 11 && (there < near_plane / 1.5 || abs(shift) * (there - far_z) < NEAR[max(i, 0)] * 0.9)) continue;
                if (there > (hole && look == 1 ? less : need)) { found = x; break; }
                if (other < 0 && there > less) other = x;
            }
            if (found < 0) found = other;
            if (found == before) break;
            before = found;
            [branch] if (found >= 0) {
                float limit = made_z(int2(found, p.y));
                float halfway = (limit + far_z) * 0.5;
                limit = max(limit * 0.85, halfway);
                int lo = p.x, hi = found;
                [loop] for (int k = 0; k < 18 && abs(hi - lo) > 1; k++) {
                    int mid = (lo + hi) / 2;
                    if (made_z(int2(mid, p.y)) > limit) hi = mid; else lo = mid;
                    // (Within a gun that points away, that is no step: its end is farther on.)
                    if (abs(hi - lo) <= 1 && limit > halfway && made_z(int2(lo, p.y)) > max(halfway, made_z(int2(hi, p.y)) * 0.97)) {
                        limit = halfway;
                        hi = lo;
                        lo = p.x;
                    }
                }
                near_z = made_z(int2(hi, p.y));
                // (A step, not a floor or a wall that comes nearer little by little.)
                float beside = made_z(int2(lo, p.y));
                if (beside >= 0 && beside > near_z * 0.97) near_z = -1;
                int2 e = int2(hi, p.y);
                int2 e2 = inside(int2(hi + dir * 3, p.y));
                if (abs(made_z(e2) - near_z) < 0.15 * near_z) e = e2;
                near_way = moved(e);
                float2 q = pf + near_way;
                [branch] if (near_z > 0 && in_old(q)) {
                    // (Halfway to what is behind, or a little nearer than that when it is far off.)
                    float behind_z = max(min((far_z + near_z) * 0.5, far_z * 1.12), near_z * 0.25);
                    // The side goes away from the eye: what is not the head's turn is less there.
                    float side_z = old_z(q);
                    float2 turn = with_head(pf, 0);
                    if (side_z > behind_z && side_z < near_z) {
                        float2 nearer = pf + turn + (near_way - turn) * (side_z / near_z);
                        if (in_old(nearer) && old_z(nearer) > behind_z) q = nearer;
                    }
                    // The hand went far since. Which point of its side is this, by its own distance? One of a
                    // side that is turned away now leads to somewhere else again: that is where the thing
                    // was, and not a part of it.
                    [branch] if (near_z > near_plane / 1.5 && any(abs(near_way - turn) > 12)) {
                        // (How the way changes with the distance: as for what is only carried along, or as
                        // it is seen to beside the edge, if it turned too.)
                        float2 slope = (near_way - turn) / near_z;
                        float most = 0;
                        [loop] for (int i = 0; i < 9; i++) {
                            int2 c = e + int2(dir * (8 + 28 * (i % 3)), (i / 3 - 1) * 28);
                            if (any(c < 0) || any(c >= int2(size))) continue;
                            float cz = made_z(c), off = abs(cz - near_z) / near_z;
                            if (off > 0.35 || off <= most) continue;
                            most = off;
                            slope = lerp((near_way - turn) / near_z, (moved(c) - near_way) / (cz - near_z), smoothstep(0.02, 0.08, off));
                        }
                        float2 last = q;
                        [loop] for (int n = 0; n < 5; n++) {
                            last = q;
                            if (in_old(q)) q = pf + near_way + slope * (max(old_z(q), behind_z) - near_z);
                        }
                        if (any(abs(q - last) > 3) || !in_old(q)) near_z = -1;
                        // (Just at its old edge it can hold still too: a thread, along where the hand was. Between
                        // two parts of a gun that moved with it, its edge is what is there.)
                        else if (hole && (far_z < near_plane / 1.5 || all(abs(behind_way - turn) <= 12))
                                 && old_range(q).x < behind_z) near_z = -1;
                    }
                    // (If it moved as what is behind it did, the place is sure, and a finger before a gun
                    // is a step that can be taken.)
                    float2 back_way = hole ? (crack ? moved(int2(far_x, p.y)) : far_x >= 0 ? behind_way : 1e6) : moved(p);
                    float d = old_z(q);
                    // (Nor is it far off for the hand and what it holds, that a breath moves a little.)
                    float apart = max(abs(near_way.x - back_way.x), abs(near_way.y - back_way.y));
                    bool held = near_z > near_plane / 1.5;
                    float step = apart < (held && d > near_plane / 1.5 ? 12 : 1.5) ? 0.5 : 0.8;
                    // (Past the frame's border: any part of the hand or of what it holds.)
                    // (0.5.124: not when it was found above to be no part of it, nor another thing much nearer, as a
                    // gun's stock that the forearm's way leads to in some rows: black stripes.)
                    if ((aside == 0 || (near_z > 0 && d < near_z * 2)) && d > max(near_plane / 1.5, far_z * 1.12) && past_border(p.x, d)) {
                        made = show(old_at_told(q), hole ? float3(0, 0.5, 1) : float3(1, 1, 0));
                        return;
                    }
                    if (near_z > 0 && (hole ? could_be(p, d) : d > behind_z)) {
                        if (goes_on(float2(hi, p.y) + near_way, q, near_z, behind_z, step)) {
                            made = show(old_at_told(q), hole ? float3(0, 0.5, 1) : float3(1, 1, 0));
                            return;
                        }
                    }
                    // Its edge, softer than its depth: as this eye had it.
                    if ((hole ? held : abs(hi - p.x) <= 12) && could_be(p, old_range(q).y)
                        && old_range(q).y > max(behind_z, near_z * 0.5) && apart < 12) {
                        made = show(old_at_told(q), float3(1, 0.7, 0.3));
                        return;
                    }
                    // What is behind, where this eye had the near thing's edge before it moved that little:
                    // from beside it, as it moved.
                    if (hole && held && apart > 0.75 && apart < 12 && abs(d - far_z) < 0.06 * far_z + 1e-5
                        && old_wide(pf + back_way).y > max(far_z * 1.12, near_plane / 1.5)) {
                        made = show(old_at_told(q), float3(0.7, 0.5, 0.3));
                        return;
                    }
                }
                // What is behind, seen through a crack of the near thing: not there.
                if (!hole && near_z > 0.01 && far_z < near_z * 0.8 && abs(hi - p.x) <= 24) {
                    int up = 0, down = 0;
                    [unroll] for (int v = 2; v >= 1; v--) {
                        if (p.y >= v && abs(made_z(p - int2(0, v)) - near_z) < 0.1 * near_z) up = v;
                        if (p.y + v < int(size.y) && abs(made_z(p + int2(0, v)) - near_z) < 0.1 * near_z) down = v;
                    }
                    if (up > 0 && down > 0) {
                        made = show(lerp(both_sides(p - int2(0, up)), frame_at(p + int2(0, down)), float(up) / float(up + down)), float3(1, 1, 1));
                        return;
                    }
                    [loop] for (int c = 1; c <= 3; c++) {
                        int2 o = int2(p.x - dir * c, p.y);
                        if (o.x < 0 || o.x >= width || abs(hi - p.x) > 3 || abs(made_z(o) - near_z) > 0.1 * near_z) continue;
                        float t = float(c) / float(c + abs(hi - p.x));
                        made = show(lerp(both_sides(o), frame_at(int2(hi, p.y)), t), float3(1, 1, 1));
                        return;
                    }
                    // All still, or nearly (a breath moves the gun), the gun and what is behind it: this eye's
                    // own last picture is what it sees now too. (The sight's glass has no depth: drawn from
                    // the frame it would be cut.)
                    float2 m = moved(p);
                    float2 o = pf + m;
                    if (all(abs(near_way - m) < 6) && in_old(o) && in_old(q)) {
                        // (Not the near thing where it was then: from beside it, as it moved.)
                        if (old_range(o).y > near_z * 0.4 && any(abs(near_way - m) > 0.75)) o = q;
                        float d = old_z(o);
                        if (abs(d - z) < 0.04 * z + 1e-5 || (d > near_z * 0.4 && d < near_z * 1.1)) {
                            made = show(old_at_told(o), float3(0.3, 1, 0.8));
                            return;
                        }
                    }
                }
            }
        }
    }
    // The forearm behind a gun close to the face, when the gun's edge is not beside it in this row (it is
    // past the picture's border, or another part of the arm is between them): this eye had something
    // within reach here, and in the frame a nearer thing, that hardly moved, stands before its place.
    [branch] if (flags & 1) {
        float2 turn = with_head(pf, 0);
        float2 q = pf + turn;
        float d = in_old(q) ? old_z(q) : 0;
        float least = max(near_plane / 1.5, far_z * 1.12);
        float at = float(p.x) - over(d);
        [branch] if (d > least && at >= 0 && at <= size.x - 1.0) {
            int2 before = int2(int(round(at)), p.y);
            // (Or a few pixels beside it: where the one starts to hide the other their soft edge is.)
            float front = guide.Load(int3(before, 0));
            [unroll] for (int i = -1; i <= 1; i += 2) {
                int2 c = inside(int2(int(round(at)) + 4 * i, p.y));
                float there = guide.Load(int3(c, 0));
                if (there > front * 1.03) { front = there; before = c; }
            }
            float2 m = way.Load(int3(before, 0));
            if (front > d * 1.03 && all(abs(m - turn) < 12)) {
                q = pf + m;
                // (Well inside it: at its edge it can have moved from here.)
                if (in_old(q) && old_range(q).x > least && could_be(p, old_z(q))) {
                    made = show(old_at_told(q), float3(1, 0.3, 0.6));
                    return;
                }
            }
        }
    }
    // The same with the hand moving: how far off is what is hidden here? For each distance the frame has one
    // place, and if a nearer thing is there, its way (less, for what is farther) leads to where that would
    // have been: it is what this eye had there, if that was as far.
    [branch] if (flags & 1) {
        float least = max(near_plane / 1.5, far_z * 1.12);
        float2 turn = with_head(pf, 0);
        [loop] for (int i = 13; i >= 0; i--) {
            float d = near_plane / 1.5 * pow(1.18, float(i));
            float at = float(p.x) - over(d);
            if (d < least || at < 0 || at > size.x - 1.0) continue;
            int2 c = int2(int(round(at)), p.y);
            float front = guide.Load(int3(c, 0));
            if (front <= d * 1.05) continue;
            float2 slope = (way.Load(int3(c, 0)) - turn) / front;
            float2 q = pf + turn + slope * d;
            if (!in_old(q)) continue;
            float there = old_z(q);
            if (abs(there - d) > 0.12 * d) continue;
            q = pf + turn + slope * there;
            if (!in_old(q)) continue;
            float again = old_z(q);
            if (abs(again - there) <= 0.05 * there && old_range(q).x > least && could_be(p, again)) {
                made = show(old_at_told(q), float3(1, 0.6, 0.8));
                return;
            }
        }
    }
    if (crack) {
        float t = float(p.x - away) / float(toward - away);
        made = show(lerp(both_sides(int2(away, p.y)), frame_at(int2(toward, p.y)), t), float3(1, 1, 1));
        return;
    }

    if (!hole) {
        // The soft edge of a near thing is mixed with what is behind it for the frame's eye; the
        // made eye's own last picture has it with what is behind it there.
        int s = int(landed.Load(int3(p, 0)) & 4095u);
        [branch] if ((asuint(shaped.Load(int3(s, p.y, 0))) & 1u) && (flags & 1)) {
            float2 m = moved(p);
            float2 q = pf + m;
            // (Of a hand that went far that place is not so exact: from a little inside it, not to draw
            // a thread of what is behind.)
            float far = width / 64;
            [branch] if (z > near_plane / 1.5 && any(abs(m - with_head(pf, 0)) > far) && any(abs(m) > far)) {
                float2 unit = float2(size) / float2(active);
                float2 from = q;
                [loop] for (int i = 0; i < 9 && old_range(q).x < z * 0.7; i++) {
                    // (The last turn: none of them, as it was.)
                    float2 by = float2(i & 2 ? 0 : (i & 1 ? -1 : 1), i & 2 ? (i & 1 ? -1 : 1) : 0);
                    q = i < 8 ? from + by * unit * (i < 4 ? 2 : 4) : from;
                }
            }
            if (in_old(q) && abs(old_wide(q).y - z) < 0.12 * z + 1e-5) {
                // (0.5.170) Far off, where both eyes see it nearly the same, no colour that the frame has not there.
                [branch] if (abs(shift) * z * 480 < width) {
                    least_of = 1e6;
                    most_of = -1e6;
                    [loop] for (int i = 0; i < 9; i++) {
                        float3 there = frame_px(inside(int2(s + i % 3 - 1, p.y + i / 3 - 1)));
                        least_of = min(least_of, there);
                        most_of = max(most_of, there);
                    }
                    float still = 1 - stirs(p, z);
                    least_of -= still;
                    most_of += still;
                }
#ifndef HOLES
                float4 now = 0;
                [branch] if (z < near_plane / 1.5) now = edge_now(p, int2(s, p.y), z, m);
                // (Not the hand nor what it holds: what is behind them is somewhere else for each eye.)
                [branch] if (now.a > 0) {
                    float3 was = now.a < 1 ? clamp(old_sharp(q), least_of, most_of) : 0;
                    made = show(lerp(was, now.rgb, now.a), float3(1, 0.5, 0));
                    return;
                }
#endif
                made = show(old_sharp_told(q), float3(1, 0, 1));
                return;
            }
        }
        float shine = 0;
#ifndef HOLES // (Never run there, but the compiler would take a minute and a half more over it.)
        // (0.5.178) A puddle, a wet street, a window: what shines in it is much farther than it is, so the frame,
        // moved as far to the side as the puddle is, has it where the other eye sees it. In every second
        // picture of this eye it jumped to the side and back. This eye's own last picture has it in its
        // place. Only for what stands still (so only where the motion says how it moved), and while the head
        // went less far since that picture than the eyes are apart: what shines does not move as the puddle
        // does then either.
        float2 shine_at = pf + moved(p);
        [branch] if ((flags & 67) == 67 && abs(shift) * z > 1) {
            float2 still = with_head(pf, z);
            float part = 1 - smoothstep(0.6, 1.1, length(still - with_head(pf, 0)) / (abs(shift) * z));
            float near_by = z * min(0.03 + 0.07 * z / near_plane, 0.1);
            [branch] if (part > 0 && in_old(shine_at) && all(abs(shine_at - pf - still) < 1.5 + 0.02 * length(still))
                         && abs(old_z(shine_at) - z) < near_by) {
                float3 was = old_at(shine_at), off = abs(was - frame_at(p));
                // (Where both have the same, the newer one.)
                part *= smoothstep(0.012, 0.035, max(off.r, max(off.g, off.b)));
                [branch] if (part > 0) {
                    part *= smooth_at(int2(int(landed.Load(int3(p, 0)) & 4095u), p.y)) * can_shine(p, z, was);
                    // (And nothing nearer beside it then, whose soft edge would be left here.)
                    shine = part > 0 && old_wide(shine_at).y < z + near_by ? part : 0;
                }
            }
        }
#endif
        // (Only what is so near that it can be.)
        float slant = 0;
        [branch] if ((flags & 1) && abs(shift) * z > 24) {
            // (What hardly moved, whole: its shine is this eye's too, and does not come and go from one
            // picture to the next. Only where the motion says how it moved.)
            float2 m = moved(p);
            slant = flags & 2 ? 1 - smoothstep(6, 20, max(abs(m.x), abs(m.y))) : 0;
            if (slant < 1) slant = max(slant, drawn_out_around(s, p.y));
            // (Little by little too where the frame's border cuts a near thing and the rest is this eye's.)
            slant = max(slant, 1 - float(shift > 0 ? s : width - 1 - s) / 48);
        }
        [branch] if (slant > shine) {
            // A side the frame sees at a slant, drawn out over what this eye sees of it: this eye
            // had it whole, if the same thing is there. (Little by little: a shine is not in the
            // same place for both eyes, and a border between them would be seen.)
            float2 q = pf + moved(p);
            float2 r = old_range(q);
            // (Beside where the hand was, that thing's soft edge would be left as a line.)
            float edge_z = z < near_plane / 1.5 ? old_wide(q).y : 0;
            if (in_old(q) && edge_z < max(near_plane / 1.5, z * 1.15) && (abs(old_z(q) - z) < 0.12 * z || abs(r.x - z) < 0.08 * z || abs(r.y - z) < 0.08 * z)) {
                made = show(lerp(frame_at(p), old_sharp(q), slant), float3(0.5, 0.5, 0));
                return;
            }
        }
        [branch] if (shine > 0) {
            made = show(lerp(frame_at(p), old_sharp(pf + moved(p)), shine), float3(0, 0.5, 1));
            return;
        }
        made = float4(frame_at(p), 1);
        return;
    }

    if (far_x < 0) { // (a line with nothing near: this eye's own, or the frame as it is.)
        float2 o = pf + with_head(pf, 0);
        [branch] if (in_old(o)) {
            float2 nearer = pf + with_head(pf, old_z(o));
            made = show(old_at_told(in_old(nearer) ? nearer : o), float3(0, 0.3, 0));
            return;
        }
        made = show(frame_px(p), float3(1, 0, 0));
        return;
    }

    // Something that passes by, between the gun and what is far: the edge of a car's roof, or who is in
    // it, seen against what is behind its windows. If its way leads to a thing as far as it, that
    // was there.
    float2 q = pf + behind_way;
    bool sure = in_old(q) && abs(old_z(q) - far_z) < 0.04 * far_z && !as_same(behind_way, with_head(float2(far_x, p.y), far_z));
    [branch] if ((flags & 1) && !sure) {
        static const int2 BY[12] = {int2(8, -20), int2(8, 20), int2(40, 0), int2(24, -60), int2(24, 60), int2(120, 0),
                                    int2(80, -110), int2(80, 110), int2(16, 160), int2(16, -160), int2(240, 60), int2(240, -60)};
        [loop] for (int i = 0; i < 24; i++) {
            int from = i & 1 ? other_x : far_x;
            if (from < 0) continue;
            int2 c = int2(from, p.y) + BY[i >> 1] * int2(from > p.x ? 1 : -1, 1);
            if (any(c < 0) || any(c >= int2(size))) continue;
            float cz = made_z(c);
            // (Not the hand or what it holds: that is looked for above.)
            if (cz < far_z * 1.1 + 1e-5 || cz > near_plane) continue;
            float2 m = moved(c);
            if (as_same(m, with_head(float2(c), cz))) continue;
            float2 o = pf + m;
            if (in_old(o) && abs(old_z(o) - cz) < 0.12 * cz && could_be(p, cz)) {
                made = show(old_at_told(o), float3(0.4, 0.2, 0));
                return;
            }
        }
    }

    // What is behind, seen by this eye the last time.
    bool seen = in_old(q);
    float2 range = seen ? old_wide(q) : float2(0, 0);
    bool behind = seen && (range.y <= far_z * 1.06 + 1e-5 || other_x < 0);
    // (Past the frame's border, where nothing says what is there: any part of the hand or the gun.)
    bool deeper = seen && old_z(q) < (other_x < 0 ? min(far_z * 0.8, near_plane / 1.5) : far_z * 0.8);
    if (other_x < 0) far_limit = near_plane / 1.5;
    // (0.5.121) What is held, that the border cuts in this very row: the part past it is nearer, and went farther.
    [branch] if (hole && aside != 0 && other_x < 0 && far_z > near_plane / 1.5 && far_x >= 0) {
        float2 part = held_part(pf, behind_way - with_head(float2(far_x, p.y), far_z), far_z);
        if (part.x >= 0 && past_border(p.x, old_z(part))) {
            made = show(old_sharp_told(part), float3(0.1, 0.8, 0.5));
            return;
        }
    }
    if (none_held && seen && old_z(q) > near_plane / 1.5) deeper = true;
    if (behind && !deeper) {
        made = show(old_sharp_told(q), float3(0, 1, 0));
        return;
    }
    // What is behind says how near what is seen there can be; not if it is the hand too, that moved.
    float still_z = far_z * 1.15;
    if (far_z > near_plane / 1.5 && any(abs(behind_way - with_head(float2(far_x, p.y), far_z)) > 3)) still_z = 0;
    // Something else was there: with the motion of something as far as it, if that moves by itself.
    float2 alike = -1;
    bool gone = false;
    bool left = false; // (and it was no part of the hand: it can still be in what is kept)
    [branch] if (seen) {
        static const int FAR[8] = {1, 4, 8, 16, 32, 64, 128, 256};
        float want = old_z(q);
        int aside = (far_x > p.x ? -1 : 1) * width / 96;
        float limit = other_x >= 0 ? made_z(int2(other_x, p.y)) * 1.03 : 1;
        [loop] for (int turn = 0; turn < 2; turn++) {
            float best = 1e9;
            int2 pick = int2(-1, -1);
            [loop] for (int k = 0; k < 48; k++) {
                int r = FAR[k / 6];
                int2 c = p;
                switch (k % 6) {
                case 0: c.x = far_x + (far_x > p.x ? r : -r); break;
                case 1: c.x = other_x + (far_x > p.x ? -r : r); if (other_x < 0) c.x = -1; break;
                case 2: c.y -= r; break;
                case 3: c.y += r; break;
                // (What walked out of this column is a little to the near side, above or below.)
                case 4: c += int2(aside, -r); break;
                default: c += int2(aside, r); break;
                }
                if (any(c < 0) || any(c >= int2(size))) continue;
                float cz = made_z(c);
                if (cz < 0) continue;
                float off = abs(cz - want) / max(want, 1e-6);
                float score = off * 200 + float(r) * 0.5;
                if (off < 0.15 && score < best) { best = score; pick = c; }
            }
            if (pick.x < 0) break;
            float2 o = pf + moved(pick);
            if (!in_old(o)) break;
            float there = old_z(o);
            // (Nearer than the near side: only what still stands where it stood.)
            bool mover = any(abs(moved(pick) - with_head(float2(pick), made_z(pick))) > 1.5);
            if (abs(there - made_z(pick)) < 0.15 * there && (there <= limit || !mover) && could_be(p, there)) {
                alike = o;
                if (gone || mover) {
                    made = show(old_at_told(o), float3(0, 1, 1));
                    return;
                }
                break;
            }
            // (It was there and has moved away: its old place is not to be used. If that is what was
            // there, and not another thing as far: it is seen where its way leads.)
            [branch] if (mover && !gone) {
                int2 now = int2(round(q - moved(pick)));
                float now_z = all(now >= 0) && all(now < int2(size)) ? made_z(now) : -1;
                gone = now_z < 0 ? all(abs(pick - p) < width / 24) : abs(now_z - want) < 0.15 * want;
                left = gone && want <= near_plane / 0.8;
            }
            want = there;
        }
    }
    if (as_one && !gone && could_be(p, old_z(q))) {
        made = show(old_at_told(q), float3(0, 0.6, 0.6));
        return;
    }
    // Something else that stood still: where the cameras say it was, if what is there is as far as
    // that.
    [branch] if (seen && far_limit > 0 && !gone) {
        float2 o = q;
        float d = old_z(o);
        [loop] for (int i = 0; i < 3; i++) {
            o = pf + with_head(pf, d);
            if (!in_old(o)) break;
            float there = old_z(o);
            if (abs(there - d) <= 0.05 * d + 1e-5) {
                float most = far_limit > near_plane / 1.5 ? max(min(near_plane / 0.8, far_limit * 0.65), still_z) : far_limit;
                if (old_wide(o).y > most) break;
                if (!could_be(p, old_wide(o).y)) break;
                made = show(old_at_told(o), float3(0, 0.3, 0));
                return;
            }
            d = there;
        }
    }
    // Next to the near thing's edge in the last picture: that edge.
    [branch] if (near_z > 0) {
        float2 n = pf + near_way;
        if (in_old(n)) {
            float2 r = old_range(n);
            float2 wide = float2(4, 0) * float2(size) / float2(active);
            float most = max(r.y, max(old_z(n + wide), old_z(n - wide)));
            if (most > near_z * 0.7 && r.y < near_z * 1.1 && could_be(p, r.y)) {
                made = show(old_at_told(n), float3(1, 0.5, 0));
                return;
            }
        }
    }
    // What this eye saw there before the hand came. (Kept by the cameras: not the inside of a car that
    // goes along with them.)
    // (Between two parts of the hand nothing beside says it.)
    bool stood = far_z > near_plane / 1.5
                 || all(abs(behind_way - with_head(float2(far_x, p.y), far_z)) < 1.5);
    [branch] if ((flags & 16) && !left && stood) {
        float z = far_z;
        [loop] for (int k = 0; k < 5; k++) {
            float2 o = pf + with_head(pf, z);
            if (any(o < -0.5) || any(o > float2(size) - 0.5)) break;
            float4 was = kept_there(kept, o);
            if (was.a < 0) break;
            if (abs(was.a - z) <= 0.05 * z + 1e-5) {
                if (!could_be(p, was.a)) break;
                made = show(was.rgb, float3(0, 0, 1));
                return;
            }
            z = was.a;
        }
    }
    // Its soft edge reaches a little into what is behind: from just beside, then.
    [branch] if (seen && !deeper) {
        float2 unit = float2(size) / float2(active);
        static const int SIDE[4] = {3, 5, 9, 15};
        [loop] for (int b = 0; b < 16; b++) {
            float2 by = float2(b & 2 ? 0 : (b & 1 ? -1 : 1), b & 2 ? (b & 1 ? -1 : 1) : 0) * unit * SIDE[b >> 2];
            if (!in_old(q + by)) continue;
            float2 r = old_wide(q + by);
            if (r.y <= far_z * 1.06 + 1e-5 && r.x >= far_z * 0.8) {
                made = show(old_at_told(q + by), float3(0.5, 1, 0.5));
                return;
            }
        }
    }
    // Where the gun was and is no more, and neither kept nor seen since: what is beside that.
    [branch] if (none_held && deeper) {
        static const int OUT[10] = {12, 24, 40, 64, 96, 140, 200, 280, 400, 600};
        [loop] for (int k = 0; k < 40; k++) {
            float2 by = float2(k & 2 ? 0 : (k & 1 ? -1 : 1), k & 2 ? (k & 1 ? -1 : 1) : 0) * OUT[k >> 2];
            float2 o = pf + with_head(pf, 0) + by;
            if (!in_old(o) || old_wide(o).y > near_plane / 0.8) continue;
            made = show(old_at_told(o), float3(0.6, 0.3, 1));
            return;
        }
    }
    if (alike.x >= 0) {
        made = show(old_at_told(alike), float3(0, 1, 1));
        return;
    }
    if (behind) {
        made = show(old_at_told(q), float3(0, 0.6, 0));
        return;
    }
    // Whatever this eye had there, if it was not the near thing itself: a little out of place is
    // better than a piece of what is beside.
    float thing = (near_z > 0 ? near_z : other_x >= 0 ? made_z(int2(other_x, p.y)) : 1) * 0.8;
    // (Nor any other part of the hand and of what it holds, that went farther than it is wide.)
    if (thing > near_plane / 1.5) thing = max(min(near_plane / 0.8, thing * 0.9), still_z);
    [branch] if (seen && old_z(q) < thing && could_be(p, old_z(q))) {
        // (From just beside, if the near thing's soft edge was there.)
        float2 o = q;
        float2 unit = float2(size) / float2(active);
        [loop] for (int k = 0; k < 8 && (old_range(o).y >= thing || !could_be(p, old_range(o).y)); k++) {
            float2 by = q + float2(k & 2 ? 0 : (k & 1 ? -1 : 1), k & 2 ? (k & 1 ? -1 : 1) : 0) * unit * (k < 4 ? 2 : 4);
            if (in_old(by) && old_range(by).y < thing && could_be(p, old_range(by).y)) o = by;
        }
        made = show(old_at_told(o), float3(0.6, 0.3, 1));
        return;
    }
    // From beside it, away from the near thing: what this eye saw there was that thing.
    [branch] if (seen && other_x >= 0) {
        static const int ASIDE[10] = {4, 8, 12, 18, 26, 38, 56, 80, 112, 160};
        [loop] for (int k = 0; k < 10; k++) {
            float2 o = q + float2(far_x > p.x ? ASIDE[k] : -ASIDE[k], 0);
            if (!in_old(o)) break;
            if (old_range(o).y < thing && could_be(p, old_range(o).y)) {
                made = show(old_at_told(o), float3(0.6, 0.3, 1));
                return;
            }
        }
    }
    // Never seen by this eye: what is next to the hole on the far side, mirrored.
    int out_dir = far_x > p.x ? 1 : -1;
    int m = far_x + out_dir * (abs(far_x - p.x) + 1);
    if (m < 0 || m >= width || made_z(int2(m, p.y)) < 0 || abs(made_z(int2(m, p.y)) - far_z) > 0.1 * far_z) {
        m = far_x;
    }
    made = show(any(beside_it > 0) ? beside_it : frame_at(int2(m, p.y)), float3(1, 0, 0));
}

[numthreads(8, 8, 1)]
void fill_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int2 p = int2(id.xy);
    float z = made_z(p);
    if ((z < 0) != hole) return;
    made = 0;
    fill(p, z);
    made.rgb = soft_outside(p, z, made.rgb);
    result[p] = made;
    out_from[p] = !hole || took_from.x > 1.5e5 ? NO_HOLE : took_from.x > 9e4 ? NO_WAY : way_packed(took_from - float2(p));
}

// --- 6 and 7 ---

// (0.5.184) What fills a hole is looked for point by point, and beside something that goes by (a car, and what is
// seen through its windows) some find another thing than all those around them: loose bits, in every second picture.
// So each asks the 24 around it, first wide and then close: where most of them agree on one way to the last picture
// and it stands nearly alone, it takes theirs.
uint asked(Texture2D<uint> from, int2 p, int step, int need) {
    uint own = from.Load(int3(p, 0));
    if (own == NO_HOLE) return own;
    float2 mine = own == NO_WAY ? 1e6 : way_there(own);
    float2 ways[24];
    int count = 0, with_me = 0;
    [loop] for (int i = 0; i < 25; i++) {
        int2 c = p + (int2(i % 5, i / 5) - 2) * step;
        if (i == 12 || any(c < 0) || any(c >= int2(size))) continue;
        uint v = from.Load(int3(c, 0));
        if (v >= NO_WAY) continue;
        float2 by = way_there(v);
        ways[count++] = by;
        with_me += all(abs(by - mine) < 1) ? 1 : 0;
    }
    [branch] if (count < need || with_me * 2 >= count) return own;
    int most = 0;
    float2 best = mine;
    [loop] for (int a = 0; a < count; a++) {
        int alike = 0;
        [loop] for (int b = 0; b < count; b++) alike += all(abs(ways[a] - ways[b]) < 1) ? 1 : 0;
        if (alike > most) { most = alike; best = ways[a]; }
    }
    return most >= need && with_me * 2 < most ? way_packed(best) : own;
}

[numthreads(8, 8, 1)]
void agree_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    out_agreed[id.xy] = asked(from_old, int2(id.xy), max(1, int(3 * size.x + 1920) / 3840), 10);
}

[numthreads(8, 8, 1)]
void mend_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int2 p = int2(id.xy);
    uint way_now = asked(agreed, p, 1, 6);
    if (way_now >= NO_WAY || way_now == from_old.Load(int3(p, 0))) return;
    float2 q = float2(p) + way_there(way_now);
    if (!in_old(q)) return;
    result[p] = float4(soft_outside(p, -1, show(old_sharp(q), float3(1, 1, 1)).rgb), 1);
}

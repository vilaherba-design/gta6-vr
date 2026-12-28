// A picture between two of the game's, or a little ahead of the last one, for one eye (between.rs).
//
// 1. field: how far each point of the eye's newest picture is, and how it moved since that eye's
//           picture before, without what the turn of the head did.
// 2. clear, splat: every point (one of four) lands where it is at the asked moment; the nearest stays.
// 3. compose: the asked picture. What is uncovered comes from the eye's picture before, from what
//           that eye saw behind the hands (othereye.hlsl keeps it), or from beside it.
//
// `part` is the moment, in frames of the game counted backwards: 0 the newest picture, 0.5 halfway
// to the one before, -0.5 half a frame ahead. Depth is reversed (near / distance): 0 is the sky.
//
// Written for this mod. `moved_from` and `made_z` read what othereye.hlsl writes, as it does itself.

cbuffer C : register(b0) {
    uint2 size;       // the picture
    float bar;        // the black bar at each side of the newest picture (pixels), and its width with them
    float full;
    float old_bar;    // the same of the picture before
    float old_full;
    float shift;      // pixels to the side, from the drawn eye to the made one, for a point at the near plane
    uint flags;       // 1: the made eye, 2: there is a picture before, 4: there is something kept, 8: colours show where from
    float part;
    float near_plane;
    float2 extent;    // half the picture at 1 m
    float4 turn_right; // the head then, seen from the head now (rows)
    float4 turn_up;
    float4 turn_back;
    float4 kept_right; // the camera of what was kept seen from the eye's now (rows; w: the way there)
    float4 kept_up;
    float4 kept_back;
};

Texture2D<float>  guide     : register(t0);
Texture2D<float2> way       : register(t1);
Texture2D<float>  shaped    : register(t2);
Texture2D<uint>   landed    : register(t3);
Texture2D<float>  other_z   : register(t4); // the other eye's, in the picture before
Texture2D<float>  far_now   : register(t5);
Texture2D<float2> moves     : register(t6);
Texture2D<uint>   splat     : register(t7);
Texture2D<float2> half_moves : register(t8);
Texture2D<float4> color     : register(t9);
Texture2D<float4> old_color : register(t10);
Texture2D<float>  old_far   : register(t11);
Texture2D<float4> kept      : register(t12);

RWTexture2D<float>  out_far   : register(u0);
RWTexture2D<float2> out_moves : register(u1);
RWTexture2D<uint>   out_splat : register(u2);
RWTexture2D<float2> out_half  : register(u3);
RWTexture2D<float4> result    : register(u4);

SamplerState edge : register(s0);

int2 inside(int2 p) { return clamp(p, int2(0, 0), int2(size) - 1); }
bool in_picture(float2 p) { return all(p >= -0.5) && all(p < float2(size) - 0.5); }
int2 cells() { return (int2(size) + 1) / 2; }

float3 ray(float2 p) { return float3(((p + 0.5) / float2(size) * 2 - 1) * float2(extent.x, -extent.y), -1); }
float2 seen(float3 v, float2 otherwise) {
    if (-v.z <= 0.1) return otherwise;
    return (0.5 + float2(0.5, -0.5) / extent * v.xy / -v.z) * float2(size) - 0.5;
}
// A place of the picture as the head was turned then, and back.
float2 turned(float2 p) {
    float3 v = ray(p);
    return seen(float3(dot(turn_right.xyz, v), dot(turn_up.xyz, v), dot(turn_back.xyz, v)), p);
}
float2 unturned(float2 p) {
    float3 v = ray(p);
    return seen(turn_right.xyz * v.x + turn_up.xyz * v.y + turn_back.xyz * v.z, p);
}

// --- 1 ---

float made_z(int2 p) {
    uint v = landed.Load(int3(p, 0));
    return v == 0 ? -1 : asfloat((v >> 12) << 10);
}

// How a point of the frame moved for the made eye, and (z) how far the thing is it goes with. A soft
// edge given to the near thing beside it goes with that.
float3 moved_from(int2 s) {
    float z = shaped.Load(int3(s, 0)), own = guide.Load(int3(s, 0));
    float3 m = float3(way.Load(int3(s, 0)), own);
    if (own < z * 0.97 - 1e-6) {
        [unroll] for (int i = 0; i < 9; i++) {
            int2 q = inside(s + int2(i % 3, i / 3) - 1);
            float there = guide.Load(int3(q, 0));
            if (there >= z * 0.999) m = float3(way.Load(int3(q, 0)), there);
        }
    }
    return m;
}

[numthreads(8, 8, 1)]
void field_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int2 p = int2(id.xy);
    float z = -1;
    float2 m = 0;
    if (flags & 1) {
        int2 from = p;
        z = made_z(p);
        [branch] if (z < 0) {
            // (Nothing of the frame landed here: it was filled with what is behind, which goes with
            // the farther side of the hole.)
            static const int STEPS[9] = {2, 4, 8, 16, 32, 64, 128, 256, 512};
            [unroll] for (int side = -1; side <= 1; side += 2) {
                float found = -1;
                [loop] for (int i = 0; i < 9; i++) {
                    int2 c = int2(p.x + side * STEPS[i], p.y);
                    if (c.x < 0 || c.x >= int(size.x)) break;
                    found = made_z(c);
                    if (found >= 0) {
                        if (z < 0 || found < z) { z = found; from = c; }
                        break;
                    }
                }
            }
        }
        if (z >= 0) m = moved_from(int2(int(landed.Load(int3(from, 0)) & 4095u), from.y)).xy;
    } else {
        z = shaped.Load(int3(p, 0));
        float3 own = moved_from(p);
        [branch] if (z < 0) {
            // A colour mixed with the near thing's beside it. If the two go together that says
            // nothing; if not, it is not used. (`way` has no eye's shift in it.)
            z = guide.Load(int3(p, 0));
            own = float3(way.Load(int3(p, 0)), z);
            float close = z;
            float2 its = own.xy;
            static const int2 ROUND[8] = {int2(-3, 0), int2(3, 0), int2(0, -3), int2(0, 3),
                                          int2(-2, -2), int2(2, -2), int2(-2, 2), int2(2, 2)};
            [unroll] for (int i = 0; i < 8; i++) {
                int2 q = inside(p + ROUND[i]);
                float there = guide.Load(int3(q, 0));
                if (there > close) { close = there; its = way.Load(int3(q, 0)); }
            }
            if (any(abs(its - own.xy) > 1)) z = -1;
        }
        // `way` is the made eye's: the shift goes back in as far as the thing is now, and out as far
        // as it was then (a hand that comes nearer does not have the same one).
        m = own.xy;
        float2 there = float2(p) + m + float2(shift * own.z, 0);
        if ((flags & 2) && in_picture(there)) {
            float was = other_z.Load(int3(inside(int2(round(there))), 0));
            if (abs(was - own.z) < 0.3 * own.z) m.x = there.x - shift * was - float(p.x);
        }
    }
    m = unturned(float2(p) + m) - float2(p);
    // (What stands still is not touched at all: as sharp as it was.)
    if (all(abs(m) < 0.3)) m = 0;
    out_far[p] = z;
    out_moves[p] = clamp(m, -16000.0, 16000.0);
}

// --- 2 ---

[numthreads(8, 8, 1)]
void clear_cs(uint3 id : SV_DispatchThreadID) {
    if (all(int2(id.xy) < cells())) out_splat[id.xy] = 0;
}

// Depth in the high 14 bits (never 0), then the way it came, in cells.
uint packed(float z, int2 by) {
    return (max(asuint(z) >> 16, 1u) << 18) | (uint(by.y + 256) << 9) | uint(by.x + 256);
}

[numthreads(8, 8, 1)]
void splat_cs(uint3 id : SV_DispatchThreadID) {
    int2 c = int2(id.xy);
    if (any(c >= cells())) return;
    float z = -1;
    int2 at = c * 2;
    [unroll] for (int i = 0; i < 4; i++) {
        int2 q = inside(c * 2 + int2(i & 1, i >> 1));
        float there = far_now.Load(int3(q, 0));
        if (there > z) { z = there; at = q; }
    }
    float2 m = moves.Load(int3(at, 0));
    out_half[c] = m;
    if (z < 0) return;
    int2 to = int2(floor((float2(at) + part * m + 0.5) * 0.5 - 0.5));
    [unroll] for (int k = 0; k < 4; k++) {
        int2 q = to + int2(k & 1, k >> 1);
        int2 by = q - c;
        if (any(q < 0) || any(q >= cells()) || any(abs(by) > 255)) continue;
        InterlockedMax(out_splat[q], packed(z, by));
    }
}

// --- 3 ---

struct Landed { float z; float2 move; };

// What landed in a cell. z below 0: nothing.
Landed landed_in(int2 c) {
    Landed l;
    l.z = -1;
    l.move = 0;
    uint v = any(c < 0) || any(c >= cells()) ? 0 : splat.Load(int3(c, 0));
    if (v != 0) {
        l.z = asfloat((v >> 18) << 16);
        int2 by = int2(int(v & 511u), int((v >> 9) & 511u)) - 256;
        l.move = half_moves.Load(int3(c - by, 0));
    }
    return l;
}

// Bicubic (Catmull-Rom) in nine looks: a plain mix would leave every other picture softer.
float3 sharp_at(Texture2D<float4> from, float2 p, float left, float wide) {
    float2 all_of = float2(wide, size.y);
    float2 at = p + float2(0.5 + left, 0.5);
    float2 mid = floor(at - 0.5) + 0.5;
    float2 f = at - mid;
    float2 w0 = f * (-0.5 + f * (1 - 0.5 * f));
    float2 w1 = 1 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 at0 = (mid - 1) / all_of, at12 = (mid + w2 / w12) / all_of, at3 = (mid + 2) / all_of;
    float3 sum = from.SampleLevel(edge, at12, 0).rgb * w12.x * w12.y;
    sum += from.SampleLevel(edge, float2(at12.x, at0.y), 0).rgb * w12.x * w0.y;
    sum += from.SampleLevel(edge, float2(at12.x, at3.y), 0).rgb * w12.x * w3.y;
    sum += from.SampleLevel(edge, float2(at0.x, at12.y), 0).rgb * w0.x * w12.y;
    sum += from.SampleLevel(edge, float2(at3.x, at12.y), 0).rgb * w3.x * w12.y;
    float weight = w12.x * w12.y + w12.x * (w0.y + w3.y) + w12.y * (w0.x + w3.x);
    return max(sum / weight, 0);
}
float3 now_at(float2 p) { return sharp_at(color, clamp(p, 0, float2(size) - 1), bar, full); }
float3 now_px(int2 p) { return color.Load(int3(p.x + int(bar), p.y, 0)).rgb; }

bool alike(float a, float b) { return a >= 0 && abs(a - b) <= 0.06 * max(a, b) + 2e-5; }

// What is kept at a place of its picture: one surface's colour, not a mix with where nothing was.
float4 kept_at(float2 p) {
    float2 at = (p + 0.5) * 0.5 - 0.5;
    int2 base = int2(floor(at)), last = cells() - 1;
    float2 f = at - float2(base);
    float own = kept.Load(int3(clamp(int2(round(at)), int2(0, 0), last), 0)).a;
    float4 sum = 0;
    [unroll] for (int i = 0; i < 4; i++) {
        int2 o = int2(i & 1, i >> 1);
        float4 v = kept.Load(int3(clamp(base + o, int2(0, 0), last), 0));
        float2 k = lerp(1 - f, f, float2(o));
        if (v.a >= 0 && abs(v.a - own) <= 0.1 * own + 1e-5) sum += float4(v.rgb, 1) * k.x * k.y;
    }
    return own < 0 || sum.a <= 0 ? float4(0, 0, 0, -1) : float4(sum.rgb / sum.a, own);
}

float4 show(float3 c, float3 mark) { return float4((flags & 8) ? lerp(c, mark, 0.7) : c, 1); }

[numthreads(8, 8, 1)]
void compose_cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    int2 p = int2(id.xy);
    if (part == 0) {
        result[p] = float4(now_px(p), 1);
        return;
    }
    float2 pf = float2(p);
    int2 base = int2(floor((pf - 0.5) * 0.5));
    float best = -1;
    float2 from = pf;
    [unroll] for (int i = 0; i < 4; i++) {
        Landed l = landed_in(base + int2(i & 1, i >> 1));
        if (l.z <= best) continue;
        float2 at = pf - part * l.move;
        if (!in_picture(at)) continue;
        int2 texel = inside(int2(round(at)));
        if (!alike(far_now.Load(int3(texel, 0)), l.z)) continue;
        // (As this very point moved, not the one that stands for four.)
        float2 finer = pf - part * moves.Load(int3(texel, 0));
        if (in_picture(finer) && alike(far_now.Load(int3(inside(int2(round(finer))), 0)), l.z)) at = finer;
        best = l.z;
        from = at;
    }
    // Beside a near thing its cells hold only that: what this point itself says, if it lands here.
    float2 mine = pf - part * moves.Load(int3(p, 0));
    if (in_picture(mine)) {
        int2 texel = inside(int2(round(mine)));
        float there = far_now.Load(int3(texel, 0));
        if (there > best && all(abs(mine + part * moves.Load(int3(texel, 0)) - pf) < 0.75)) {
            best = there;
            from = mine;
        }
    }
    if (best >= 0) {
        result[p] = float4(all(abs(from - pf) < 0.02) ? now_px(p) : now_at(from), 1);
        return;
    }

    // Uncovered. What is behind goes with the farthest thing beside it.
    static const int2 WAYS[8] = {int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1),
                                 int2(1, 1), int2(-1, 1), int2(1, -1), int2(-1, -1)};
    Landed behind;
    behind.z = -1;
    behind.move = 0;
    int2 beside = p;
    [loop] for (int w = 0; w < 8; w++) {
        [loop] for (int away = 1; away <= 128; away *= 2) {
            int2 c = p / 2 + WAYS[w] * away;
            Landed l = landed_in(c);
            if (l.z < 0) continue;
            if (behind.z < 0 || l.z < behind.z * 0.98) { behind = l; beside = c * 2; }
            break;
        }
    }
    if (behind.z < 0) {
        result[p] = show(now_px(p), float3(1, 0, 1));
        return;
    }
    float z = behind.z;
    float2 at = pf - part * behind.move;
    // (A crack between two points that went apart.)
    if (in_picture(at) && alike(far_now.Load(int3(inside(int2(round(at))), 0)), z)) {
        result[p] = show(now_at(at), float3(1, 1, 0));
        return;
    }
    [branch] if (flags & 2) {
        float2 then = turned(at + behind.move);
        if (in_picture(then)) {
            float was = old_far.Load(int3(inside(int2(round(then))), 0));
            if (was >= 0 && was <= z * 1.1 + 2e-5) {
                result[p] = show(sharp_at(old_color, then, old_bar, old_full), float3(0, 1, 0));
                return;
            }
        }
    }
    [branch] if (flags & 4) {
        float3 v = ray(at);
        float4 got = -1;
        float guess = z;
        [loop] for (int k = 0; k < 4; k++) {
            float3 q = float3(dot(kept_right.xyz, v), dot(kept_up.xyz, v), dot(kept_back.xyz, v));
            q += float3(kept_right.w, kept_up.w, kept_back.w) * (guess / near_plane);
            float2 o = seen(q, -1e6);
            if (!in_picture(o)) break;
            float4 was = kept_at(o);
            if (was.a < 0 || was.a > z * 1.15 + 2e-5) break;
            got = was;
            if (abs(was.a - guess) <= 0.02 * guess + 1e-6) break;
            guess = was.a;
        }
        if (got.a >= 0) {
            result[p] = show(got.rgb, float3(0, 0.5, 1));
            return;
        }
    }
    // Nobody saw it: what is beside it, turned over as in a mirror.
    float2 mirror = float2(2 * beside - p) - part * behind.move;
    if (!in_picture(mirror) || !alike(far_now.Load(int3(inside(int2(round(mirror))), 0)), z)) {
        mirror = float2(beside) - part * behind.move;
    }
    result[p] = show(now_at(mirror), float3(1, 0, 0));
}

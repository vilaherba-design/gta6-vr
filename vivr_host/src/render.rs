//! Draws a copied game picture into an image of the headset's swapchain: one triangle over the
//! whole target, with the change of colour encoding the two formats need.
//!
//! Everything here runs on the headset thread, on a command queue of its own (the one the OpenXR
//! session was made with), never on the queue Darner presents with.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use windows::core::{s, w, Interface, HRESULT, PCSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use crate::capture::Frame;
use crate::log;

/// Command allocators (and descriptors) the draws rotate through.
const ALLOCATORS: usize = 4;

const SHADER: &str = r#"
// (0.5.17) The picture fades to black over this part of its width/height at its edges (0: off;
// the setting `edge_fade`, put in front of this text as a #define when the shaders are made).
#ifndef EDGE_FADE
#define EDGE_FADE 0.0
#endif
// (0.5.18) Settings put in front as #defines too (ideas from larp-vr's vrstereo.hlsl, GPL-3.0,
// github.com/egaliTechnology/larp-vr, crates/larp-gpu/src/vr/vrstereo.hlsl, v0.9.8):
// DEPTH_NEAREST (`stereo_depth_nearest`): the nearest depth of the 2 x 2 around each point;
// FINE_FILTER (`fine_filter`): Catmull-Rom, or the footprint averaged when made smaller.
#ifndef DEPTH_NEAREST
#define DEPTH_NEAREST 0
#endif
#ifndef FINE_FILTER
#define FINE_FILTER 0
#endif
Texture2D src : register(t0);
Texture2D<float> dep : register(t1);
// Alternate-eye stereo: the newest picture drawn for this eye (and its depth).
Texture2D hsrc : register(t2);
Texture2D<float> hdep : register(t3);
SamplerState smp : register(s0);
cbuffer C : register(b0) {
    uint src_linear; uint dst_srgb; uint view; uint steps;
    float eye; float k; float max_shift; float edge;
    float2 depth_used; float inverted; float bars;
    float fill; float fill_margin; float fill_blur; float fill_blur_v;
    // alt: 0 the picture is from between the eyes; 1 it was drawn for this eye (shown as it is);
    // 2 it was drawn for the other eye (moved the whole way, gaps from hsrc when `hist`).
    float alt; float hist; float hist_used_x; float hist_used_y;
    // (0.5.95) For the markers: the camera the interface was drawn for (world, Z up). `cam_right.w`,
    // `cam_forward.w`: the view's tangents to a side and up; `cam_up.w`: there is a memory (t2).
    float4 cam_right; float4 cam_forward; float4 cam_up;
    // (0.5.166) The look of the game's picture: contrast, colour, shadows (`look`) and the CAS
    // sharpening (`sharpen`, 0 off to 1). All 0: the picture as the game made it.
    float4 tone;
};

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs(uint id : SV_VertexID) {
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float3 to_linear(float3 c) {
    float3 lo = c / 12.92;
    float3 hi = pow(abs((c + 0.055) / 1.055), 2.4);
    return lerp(lo, hi, step(0.04045, c));
}

float3 to_srgb(float3 c) {
    float3 lo = c * 12.92;
    float3 hi = 1.055 * pow(abs(c), 1.0 / 2.4) - 0.055;
    return lerp(lo, hi, step(0.0031308, c));
}

float3 encode(float3 c) {
    // The target stores what is written as it is (dst_srgb = 0) or encodes it itself (1); the
    // source holds encoded values (src_linear = 0) or linear ones (1).
    if (src_linear != 0 && dst_srgb == 0) c = to_srgb(c);
    if (src_linear == 0 && dst_srgb != 0) c = to_linear(c);
    return c;
}

// (0.5.166) The look (`tone`), on encoded values (not for HDR10 ones). Black stays black, white stays
// white and a lighter grey is never made the darker one: shadows lifted or sunk, an S curve through
// 0.6 (the game's daylight is bright: about its middle), then the dull colours moved more than the
// strong ones (far up, strong colours reach their limit).
float3 look(float3 c, float2 at) {
    if (!any(tone.xyz)) return c;
    if (src_linear != 0) c = to_srgb(saturate(c));
    c = saturate(c);
    c += tone.z * c * (1.0 - c) * (1.0 - c);
    c += tone.x * c * (1.0 - c) * (c - 0.6) * (5.0 / 3.0);
    float grey = dot(c, float3(0.2126, 0.7152, 0.0722));
    float vivid = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
    c = lerp(grey.xxx, c, 1.0 + (tone.y > 0.0 ? tone.y * (1.0 - vivid) : tone.y));
    // Half a step of 8 bits of noise (interleaved gradient noise), or skies would show bands.
    c += (frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    c = saturate(c);
    return src_linear != 0 ? to_linear(c) : c;
}

// (0.5.17) 1 inside, falling to 0 at the picture's edges (idea from larp-vr's window edge fade).
float edge_fade(float2 uv) {
    if (EDGE_FADE <= 0.0) return 1.0;
    float2 d = min(uv, 1.0 - uv);
    return smoothstep(0.0, 1.0, saturate(min(d.x, d.y) / EDGE_FADE));
}

// (0.5.18) 9-tap Catmull-Rom (with bilinear taps): sharper than bilinear when made bigger.
float3 catmull_rom(Texture2D t, float2 uv) {
    float w, h;
    t.GetDimensions(w, h);
    float2 size = float2(w, h);
    float2 p = uv * size - 0.5;
    float2 tc = floor(p) + 0.5;
    float2 f = p - floor(p);
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 a = (tc - 1.0) / size;
    float2 b = (tc + w2 / w12) / size;
    float2 d = (tc + 2.0) / size;
    float3 r = (t.SampleLevel(smp, float2(a.x, a.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, a.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, a.y), 0).rgb * w3.x) * w0.y;
    r += (t.SampleLevel(smp, float2(a.x, b.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, b.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, b.y), 0).rgb * w3.x) * w12.y;
    r += (t.SampleLevel(smp, float2(a.x, d.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, d.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, d.y), 0).rgb * w3.x) * w3.y;
    return saturate(r);
}

// (0.5.18) The picture at `uv`; `px`: one target pixel in uv (ddx/ddy, taken at the shader's
// start). Several source pixels in one target pixel: their average (2 x 2 to 4 x 4), no shimmer.
float3 fine(Texture2D t, float2 uv, float2 px) {
    float3 r = float3(0.0, 0.0, 0.0);
    float w, h;
    t.GetDimensions(w, h);
    float2 spp = px * float2(w, h);
    float m = max(spp.x, spp.y);
    if (FINE_FILTER == 0) {
        r = saturate(t.SampleLevel(smp, uv, 0).rgb);
    } else if (m > 1.25) {
        uint n = (uint)clamp(ceil(m), 2.0, 4.0);
        float inv = 1.0 / float(n);
        [loop] for (uint y = 0; y < n; y++) {
            [loop] for (uint x = 0; x < n; x++) {
                float2 o = (float2(float(x) + 0.5, float(y) + 0.5) * inv - 0.5) * px;
                r += saturate(t.SampleLevel(smp, uv + o, 0).rgb);
            }
        }
        r *= inv * inv;
    } else {
        r = catmull_rom(t, uv);
    }
    return r;
}

// (0.5.18) CAS sharpening of `c` (read at `uv`) from its 4 neighbours a pixel (or a footprint) away.
float3 sharpen(Texture2D t, float2 uv, float2 px, float3 c) {
    if (tone.w <= 0.0) return c;
    float w, h;
    t.GetDimensions(w, h);
    float2 st = max(1.0 / float2(w, h), px);
    float3 nn = saturate(t.SampleLevel(smp, uv - float2(0.0, st.y), 0).rgb);
    float3 so = saturate(t.SampleLevel(smp, uv + float2(0.0, st.y), 0).rgb);
    float3 we = saturate(t.SampleLevel(smp, uv - float2(st.x, 0.0), 0).rgb);
    float3 ea = saturate(t.SampleLevel(smp, uv + float2(st.x, 0.0), 0).rgb);
    float3 mn = min(c, min(min(nn, so), min(we, ea)));
    float3 mx = max(c, max(max(nn, so), max(we, ea)));
    float3 amp = sqrt(saturate(min(mn, 1.0 - mx) / max(mx, 1e-5)));
    float3 wgt = amp * (-1.0 / lerp(8.0, 5.0, saturate(tone.w)));
    return saturate((c + (nn + so + we + ea) * wgt) / (1.0 + 4.0 * wgt));
}

float3 fine_sharp(Texture2D t, float2 uv, float2 px) {
    return sharpen(t, uv, px, fine(t, uv, px));
}

float4 ps(V i) : SV_Target {
    float2 px = abs(float2(ddx(i.uv.x), ddy(i.uv.y)));
    float3 c = fine_sharp(src, i.uv, px);
    return float4(encode(look(c, i.pos.xy)) * edge_fade(i.uv), 1.0);
}

// The game's interface for its panel: alpha kept. c.alpha mode (`view`): 0 the colour is already
// multiplied by alpha, 1 it is not, 2 alpha counts the other way (1 = see-through). `k`: brightness.
// (0.5.86) For the markers over the world, the interface is drawn again in parts: `steps` 1 its rows
// `depth_used` (from, to) without what is written about a marker, 2 that alone. Its place is `alt`,
// `hist`, `hist_used_x`, `hist_used_y` (left, top, right, bottom), and `fill` how much lower than in
// a 16:9 interface it is. `written`: how much it is there, from the plain edge of its box.
// (0.5.95) `steps` 3: what sticks out over the radar's top (an icon at its edge), for the panel.
float written() {
    float a = 1.0;
    [loop] for (int n = 0; n < 5; n++) {
        float4 c = saturate(src.SampleLevel(smp, float2(0.5415, 0.5 + (n - 2) * 0.04 * fill), 0));
        if (view == 2) c.a = 1.0 - c.a;
        a = min(a, c.a);
    }
    return saturate(a * 8.0);
}

// (0.5.97) What can be done with a marker comes a moment before the box of what is written about it,
// and goes down as the box grows: whether there is anything where its buttons or the box's edge pass.
// Then nothing there is remembered; a part alone would cut the icons in two (0.5.91 to 0.5.95).
bool writing() {
    float a = 0.0;
    [loop] for (int n = 0; n < 72; n++) {
        float x = n % 3 == 0 ? 0.5415 : (n % 3 == 1 ? 0.553 : 0.5565);
        float4 c = saturate(src.SampleLevel(smp, float2(x, 0.5 + (0.01 + (n / 3) * 0.0075) * fill), 0));
        a = max(a, view == 2 ? 1.0 - c.a : c.a);
    }
    return a > 0.0;
}

bool in_card(float2 uv) {
    return uv.x > alt && uv.x < hist_used_x && uv.y > hist && uv.y < hist_used_y;
}

// How much the radar is there: it covers these places whole, or none.
float radar() {
    float a = 1.0;
    [loop] for (int n = 0; n < 6; n++) {
        float2 at = float2(0.04 + 0.08 * (n % 3), depth_used.y + (n < 3 ? 0.04 : 0.14) * fill);
        float4 c = saturate(src.SampleLevel(smp, at, 0));
        if (view == 2) c.a = 1.0 - c.a;
        a = min(a, c.a);
    }
    return saturate(a * 8.0);
}

// The place over the radar's top (`math::radar_top`).
bool over_radar(float2 uv) {
    return uv.x < RADAR_WIDE && uv.y > depth_used.y - RADAR_OVER * fill;
}

// (0.5.95) What the game writes about a marker covers the markers behind it in its picture, over a
// much wider part of the view than it is shown on. So the markers are remembered by the direction
// they were seen in: a picture of all the directions around (yaw across, 120 degrees of pitch down).
static const float TURN = 6.2831853;
static const float PITCHES = 2.0943951;

float4 remembered(float2 uv) {
    float2 t = (uv - 0.5) * 2.0 * float2(cam_right.w, -cam_forward.w);
    float3 d = normalize(cam_forward.xyz + cam_right.xyz * t.x + cam_up.xyz * t.y);
    float2 at = float2(0.5 + atan2(d.x, d.y) / TURN, 0.5 - asin(clamp(d.z, -1.0, 1.0)) / PITCHES);
    return hsrc.SampleLevel(smp, at, 0);
}

// Puts what the interface shows now into that memory; what cannot be seen now stays as it was.
float4 ps_remember(V i) : SV_Target {
    float yaw = (i.uv.x - 0.5) * TURN;
    float pitch = (0.5 - i.uv.y) * PITCHES;
    float3 d = float3(sin(yaw) * cos(pitch), cos(yaw) * cos(pitch), sin(pitch));
    float ahead = dot(d, cam_forward.xyz);
    if (ahead < 0.05) discard;
    float2 t = float2(dot(d, cam_right.xyz), dot(d, cam_up.xyz)) / ahead;
    float2 uv = 0.5 + t / (2.0 * float2(cam_right.w, -cam_forward.w));
    // Not the icons kept at the view's edges, which are of places outside it.
    if (uv.x < 0.05 || uv.x > 0.95 || uv.y < depth_used.x || uv.y > depth_used.y) discard;
    // Nor the marker looked at, which has the ring around it, its icon larger and the distance below
    // until another is (also as the head turns away from it): it stays as it was seen before.
    float2 m = (uv - 0.5) / float2(1.0, fill);
    if (m.x > -0.1 && m.x < 0.06 && m.y > -0.07 && m.y < 0.08) discard;
    if (in_card(uv) && (written() > 0.0 || writing())) discard;
    if (over_radar(uv) && radar() > 0.0) discard;
    float4 c = saturate(src.SampleLevel(smp, uv, 0));
    if (view == 2) c.a = 1.0 - c.a;
    if (view == 1) c.rgb *= c.a;
    return c;
}

// (0.5.106) The game's cinema bars, over and under a cutscene that is seen around the head, would be
// two black stripes in the air. As larp-vr finds them (`is_letterbox_bar` in its vrstereo.hlsl,
// v0.9.42, GPL-3.0): rows black at both sides, over a middle that is not. Changed for this mod: only
// in the rows near the top and the bottom, and what is written on a bar stays: the bar's black is
// taken out from under it, down to what covers the whole picture (a fade to black, a menu).
static const float BARS_REACH = 0.2;

float4 ui_at(float2 uv) {
    float4 c = saturate(src.SampleLevel(smp, uv, 0));
    if (view == 2) c.a = 1.0 - c.a;
    if (view == 1) c.rgb *= c.a;
    return c;
}

float brightest(float4 c) {
    return max(c.r, max(c.g, c.b));
}

// How much black there is on both sides of a row, at the most.
float black_beside(float y) {
    float2 a = float2(0.0, 0.0);
    [loop] for (int n = 0; n < 6; n++) {
        float x = n % 3 == 0 ? 0.015 : (n % 3 == 1 ? 0.05 : 0.12);
        float4 c = ui_at(float2(n < 3 ? x : 1.0 - x, y));
        if (brightest(c) < 0.025) {
            if (n < 3) a.x = max(a.x, c.a);
            else a.y = max(a.y, c.a);
        }
    }
    return min(a.x, a.y);
}

// (0.5.140) How much black the game has put over the whole of its interface (a fade): the least at
// places all over it, and 0 unless it is black there.
float whole_black() {
    float least = 1.0, light = 1.0;
    [loop] for (int n = 0; n < 12; n++) {
        float4 c = ui_at(float2((float(n % 4) + 0.5) * 0.25, (float(n / 4) + 0.5) / 3.0));
        if (c.a < least) light = brightest(c);
        else if (c.a == least) light = min(light, brightest(c));
        least = min(least, c.a);
    }
    return light < 0.025 ? least : 0.0;
}

// The game's newest picture (t0) is black all over: 1, else 0.
float scene_black() {
    [loop] for (int n = 0; n < 48; n++) {
        float2 uv = float2((float(n % 8) + 0.5) * 0.125, (float(n / 8) + 0.5) / 6.0);
        if (brightest(src.SampleLevel(smp, uv, 0)) > 0.0008) return 0.0;
    }
    return 1.0;
}

// That black over each eye's picture, which is wider than the panel. No fade: no triangle.
// `steps` 5: for the game's own picture gone black. An eye with its last one, or with one made of
// it, would go on seeing it for a moment after the other.
struct F { float4 pos : SV_Position; nointerpolation float a : TEXCOORD0; };

F vs_fade(uint id : SV_VertexID) {
    F o;
    o.a = steps == 5 ? scene_black() : whole_black();
    // The game dims what is encoded; an sRGB target is blended as light.
    if (dst_srgb != 0) o.a = 1.0 - pow(saturate(1.0 - o.a), 2.2);
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = o.a > 0.02 ? float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0)
                       : float4(-2.0, -2.0, 0.0, 1.0);
    return o;
}

float4 ps_fade(F i) : SV_Target {
    return float4(0.0, 0.0, 0.0, i.a);
}

float4 without_bar(float4 c, float y) {
    if (y > BARS_REACH && y < 1.0 - BARS_REACH) return c;
    float everywhere = max(ui_at(float2(0.015, 0.5)).a, ui_at(float2(0.985, 0.5)).a);
    if (black_beside(y) <= everywhere + 0.02) return c;
    c.a = min(c.a, max(brightest(c), everywhere));
    return c;
}

// (0.5.176) What is shown on the left wrist is left out of the panel. `eye` says what (the bits of
// `math::OFF_*`): the radar, the corner with the stars, the rounds and the gun, the health. The game moves
// these things, so where they are is read from its picture. Places here are columns and rows of a 1920 x
// 1080 interface (measured in the game's own); `fill`: as above.
float cover(float x, float y) {
    float v = y / 1080.0;
    v = v < 0.5 ? v * fill : 1.0 - (1.0 - v) * fill;
    float a = saturate(src.SampleLevel(smp, float2(x / 1920.0, v), 0).a);
    return view == 2 ? 1.0 - a : a;
}
bool filled(float x, float y) { return cover(x, y) > 0.02; }

// The radar's top with the icons on its edge. The name of a place may be written just over it (rows 772 to
// 811), which stays.
float radar_from() {
    return filled(40.0, 790.0) && filled(90.0, 790.0) ? 812.0 : 790.0;
}

// The money: two round icons under one another (36 wide, in columns 1853 to 1888, 37 apart), the first from
// row `y` on. Nothing else there is filled and empty at all these places.
bool money_at(float y) {
    if (!filled(1856.0, y + 18.0) || !filled(1886.0, y + 18.0)) return false;
    bool is = true;
    [unroll] for (int n = 0; n < 2; n++) {
        float top = y + 37.0 * n;
        is = is && filled(1856.0, top + 18.0) && filled(1886.0, top + 18.0)
            && filled(1870.5, top + 4.0) && filled(1870.5, top + 31.0)
            && !filled(1854.5, top + 2.0) && !filled(1887.0, top + 2.0)
            && !filled(1854.5, top + 33.5) && !filled(1887.0, top + 33.5);
    }
    return is;
}

// Where in that corner the money begins, which is not on the wrist: alone, or under the gun, the stars or
// both (each pushes what follows down). Far below: there is none.
float money_from() {
    float at = 1080.0;
    if (money_at(197.0)) at = 197.0;
    if (money_at(155.0)) at = 155.0;
    if (money_at(122.0)) at = 122.0;
    if (money_at(102.0)) at = 102.0;
    if (money_at(80.0)) at = 80.0;
    if (money_at(27.0)) at = 27.0;
    return at;
}

// The health's bar is there: its round icon is in rows 23 to 48. Without it the other bars move up, and the
// first one's is in rows 32 to 57.
bool health_there() {
    return filled(44.5, 26.0) && filled(36.0, 35.5) && filled(53.0, 35.5)
        && !filled(33.0, 24.0) && !filled(56.0, 24.0) && !filled(33.0, 47.0) && !filled(56.0, 47.0);
}

// The widest subtitles reach over the radar's right edge (column 448): at that row something goes on to the
// right of where the radar's icons end.
bool words_at(float y) {
    if (y < 850.0 || y > 1010.0) return false;
    float a = 0.0;
    [unroll] for (int n = 0; n < 24; n++) {
        a = max(a, cover(484.0 + 6.0 * (n % 8), y + 11.0 * (n / 8 - 1)));
    }
    return a > 0.02;
}

bool on_wrist(float2 uv) {
    uint off = (uint)(eye + 0.5);
    if (off == 0) return false;
    float v = uv.y < 0.5 ? uv.y / fill : 1.0 - (1.0 - uv.y) / fill;
    float2 p = float2(uv.x * 1920.0, v * 1080.0);
    bool low = uv.y > 0.5;
    if ((off & 1) != 0 && low && p.x < 481.0 && p.y > 789.0) {
        return p.y > radar_from() && radar() > 0.0 && (p.x < 448.5 || !words_at(p.y));
    }
    float foot = (off & 8) != 0 ? CORNER_LOW * 1080.0 : 200.0;
    if ((off & 2) != 0 && !low && p.x > 1640.0 && p.y < foot) return p.y < money_from() - 1.5;
    if ((off & 4) != 0 && !low && p.x > 28.0 && p.x < 292.0 && p.y > 20.5 && p.y < 50.5) return health_there();
    return false;
}

// (0.5.180) The game draws its interface anew for each eye's picture, and the prompts that hang on things in the
// world (a door, a car) are where that eye sees the thing: on the one panel for both eyes they jumped from
// side to side. With `edge` on, this is the other eye's interface, and what is shown is the last one drawn
// for the first eye (t2, as it was drawn on the panel), but for the radar, which hangs on nothing and turns.
bool held_there(float2 uv) {
    if (edge <= 0.0) return false;
    float v = uv.y < 0.5 ? uv.y / fill : 1.0 - (1.0 - uv.y) / fill;
    return uv.y < 0.5 || uv.x * 1920.0 > 481.0 || v * 1080.0 < 789.0;
}

float4 ps_ui(V i) : SV_Target {
    if (steps == 0 && held_there(i.uv)) return hsrc.Load(int3(int2(i.pos.xy), 0));
    float there = 1.0;
    float behind = 0.0;
    if (steps == 1) {
        i.uv.y = lerp(depth_used.x, depth_used.y, i.uv.y);
        if (in_card(i.uv)) behind = written();
        if (over_radar(i.uv)) there = 1.0 - radar();
    } else if (steps == 2) {
        i.uv = lerp(float2(alt, hist), float2(hist_used_x, hist_used_y), i.uv);
        there = written();
    } else if (steps == 3) {
        i.uv = lerp(float2(0.0, depth_used.y - RADAR_OVER * fill), float2(RADAR_WIDE, depth_used.y), i.uv);
        there = radar();
    } else if (steps == 5 || steps == 6) {
        // (0.5.176) The wrist's own parts: the radar, the corner without the money.
        i.uv = lerp(float2(alt, hist), float2(hist_used_x, hist_used_y), i.uv);
        float v = i.uv.y < 0.5 ? i.uv.y / fill : 1.0 - (1.0 - i.uv.y) / fill;
        if (steps == 5 && v * 1080.0 < radar_from()) return float4(0.0, 0.0, 0.0, 0.0);
        if (steps == 6 && v * 1080.0 > money_from() - 1.5) return float4(0.0, 0.0, 0.0, 0.0);
    } else if (on_wrist(i.uv)) {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    if (there <= 0.0) return float4(0.0, 0.0, 0.0, 0.0);
    // (0.5.16) The game's centre reticle: a small round hole in the middle of the interface
    // (`max_shift` here: its radius in heights of the picture; 0 = none).
    if (max_shift > 0.0) {
        float w, h;
        src.GetDimensions(w, h);
        float2 d = (i.uv - 0.5) * float2(w / max(h, 1.0), 1.0);
        if (dot(d, d) < max_shift * max_shift) return float4(0.0, 0.0, 0.0, 0.0);
    }
    float4 c = saturate(src.SampleLevel(smp, i.uv, 0));
    if (view == 2) c.a = 1.0 - c.a;
    if (view == 1) c.rgb *= c.a;
    if (steps == 4) c = without_bar(c, i.uv.y);
    // (0.5.140) A fade is over the eyes' pictures already: what is written stays (`inverted`: 1).
    if (inverted > 0.0) {
        float e = whole_black();
        if (e > 0.02) c.a = max(brightest(c), (c.a - e) / max(1.0 - e, 0.02));
    }
    if (behind > 0.0) {
        c *= 1.0 - behind;
        if (cam_up.w > 0.0) c += remembered(i.uv) * behind;
    }
    if (c.a <= 0.0) return float4(0.0, 0.0, 0.0, 0.0);
    float3 straight = saturate(c.rgb / c.a * k);
    return float4(encode(straight) * c.a, c.a) * there;
}

// How far (in widths of the picture) what is seen at `uv` of the game's picture moves sideways
// for one eye: nearer things move more. The depth is the title's own (1 at the near plane, 0 far
// away, when inverted), so the move is the depth times a constant.
//
// The game leaves a black bar at each side of its picture (`bars`, in widths of the picture): the
// depth is of what lies between them. The bars themselves are far away.
float shift_at(float u, float v) {
    float du = (u - bars) / (1.0 - 2.0 * bars);
    if (du < 0.0 || du > 1.0) return 0.0;
    int2 last = int2(depth_used) - 1;
    int2 p = clamp(int2(float2(du, v) * depth_used), int2(0, 0), last);
    float d = dep.Load(int3(p, 0));
    if (DEPTH_NEAREST != 0) {
        // (0.5.18) The game's depth moves by a part of a pixel each frame (TAA): the nearest of
        // the 2 x 2 keeps the edges of near things still.
        float d1 = dep.Load(int3(min(p + int2(1, 0), last), 0));
        float d2 = dep.Load(int3(min(p + int2(0, 1), last), 0));
        float d3 = dep.Load(int3(min(p + int2(1, 1), last), 0));
        d = inverted != 0 ? max(max(d, d1), max(d2, d3)) : min(min(d, d1), min(d2, d3));
    }
    if (inverted == 0) d = 1.0 - d;
    return min(saturate(d) * k, max_shift);
}

// The same for this eye's own last picture (its depth, as it was drawn).
float hist_shift_at(float u, float v) {
    float du = (u - bars) / (1.0 - 2.0 * bars);
    if (du < 0.0 || du > 1.0) return 0.0;
    float2 used = float2(hist_used_x, hist_used_y);
    int2 last = int2(used) - 1;
    int2 p = clamp(int2(float2(du, v) * used), int2(0, 0), last);
    float d = hdep.Load(int3(p, 0));
    if (DEPTH_NEAREST != 0) {
        float d1 = hdep.Load(int3(min(p + int2(1, 0), last), 0));
        float d2 = hdep.Load(int3(min(p + int2(0, 1), last), 0));
        float d3 = hdep.Load(int3(min(p + int2(1, 1), last), 0));
        d = inverted != 0 ? max(max(d, d1), max(d2, d3)) : min(min(d, d1), min(d2, d3));
    }
    if (inverted == 0) d = 1.0 - d;
    return min(saturate(d) * k, max_shift);
}

// One eye's picture made from the game's (drawn from between the eyes) and its depth. For each
// point of the eye's picture, a ray is walked from near to far along the row: at move `s` it is
// over the game's picture at u + eye * s, and it has reached what is seen there once that thing's
// own move is at least `s`.
float4 ps_stereo(V i) : SV_Target {
    float u = i.uv.x;
    float v = i.uv.y;
    float2 px = abs(float2(ddx(i.uv.x), ddy(i.uv.y)));
    if (alt == 4.0) {
        // (0.5.19) PureDark AFW: this eye's picture made from the other eye's frame (hsrc),
        // without the side bars (hist_used_x: the bar, in widths of the picture).
        float b = hist_used_x;
        float du = (u - b) / max(1.0 - 2.0 * b, 1e-3);
        float3 o = float3(0.0, 0.0, 0.0);
        if (du >= 0.0 && du <= 1.0) {
            o = fine_sharp(hsrc, float2(du, v), px * float2(1.0 / max(1.0 - 2.0 * b, 1e-3), 1.0));
            // (0.5.20) Where the frame's camera saw nothing (the band at the side, the gap behind
            // near things: the plugin's own coverage, t1 = its alpha), this eye's own last real
            // picture (t0) instead of the plugin's stretched fill (hist_used_y: there is one).
            if (hist_used_y > 0.5) {
                float cov = dep.SampleLevel(smp, float2(du, v), 0);
                float keep = smoothstep(0.2, 0.8, cov);
                if (keep < 1.0) o = lerp(fine_sharp(src, i.uv, px), o, keep);
            }
        }
        return float4(encode(look(saturate(o), i.pos.xy)) * edge_fade(i.uv), 1.0);
    }
    if (alt == 1.0 || alt == 3.0) {
        // Drawn from this eye (3: its own last picture, pure alternate eyes): nothing to move,
        // no gap.
        float3 o = alt == 3.0 ? fine_sharp(hsrc, i.uv, px) : fine_sharp(src, i.uv, px);
        o = encode(look(saturate(o), i.pos.xy));
        if (view == 1) {
            float g = shift_at(u, v) / max(max_shift, 1e-6);
            o = float3(g, g, g);
            if (dst_srgb != 0) o = to_linear(o);
        }
        return float4(o * edge_fade(i.uv), 1.0);
    }
    float found = 0.0;
    // In the gap behind a rim: the far side's own move there (else -1).
    float rim_d = -1.0;
    float sp = max_shift;
    float dp = shift_at(u + eye * sp, v);
    if (dp >= sp) {
        found = sp; // nearer than the nearest this is made for: shown at that nearest
    } else {
        float st = max_shift / float(steps);
        [loop] for (uint n = 1; n <= steps; n++) {
            float s = max(max_shift - st * float(n), 0.0);
            float dc = shift_at(u + eye * s, v);
            if (dc >= s) {
                if (dc - dp > edge) {
                    // The ray went behind the rim of something nearer: this eye sees past it
                    // what the game's picture does not have. The rim is looked for, and what is
                    // beside it (farther) is shown: mirrored at the rim (fill 1), repeated
                    // (fill 0) or in between, `fill_margin` past the rim.
                    float lo = s;
                    float hi = sp;
                    float dhi = dp;
                    for (int j = 0; j < 5; j++) {
                        float m = 0.5 * (lo + hi);
                        float dm = shift_at(u + eye * m, v);
                        if (dm - dhi > 0.5 * edge) { lo = m; } else { hi = m; dhi = dm; }
                    }
                    float g = max(hi - dhi, 0.0);
                    found = max(hi + fill_margin + fill * g, dhi);
                    rim_d = dhi;
                } else {
                    float fc = dc - s;
                    float fp = dp - sp;
                    found = s + (sp - s) * fc / max(fc - fp, 1e-7);
                }
                break;
            }
            sp = s;
            dp = dc;
        }
    }
    // (0.5.18) Away from the gaps: the fine reading and the sharpening (not in a gap's fill).
    float3 c = rim_d < 0.0 ? fine_sharp(src, float2(u + eye * found, v), px) : saturate(src.SampleLevel(smp, float2(u + eye * found, v), 0).rgb);
    bool real = false;
    if (alt == 2.0 && hist != 0.0 && rim_d >= 0.0) {
        // In the gap: what this eye really saw there in its own last picture, when that was the
        // far side (not the near thing, which may have moved since).
        if (hist_shift_at(u, v) - rim_d <= edge) {
            c = saturate(hsrc.SampleLevel(smp, i.uv, 0).rgb);
            real = true;
        }
    }
    if (!real && fill_blur > 0.0 && rim_d >= 0.0) {
        // The gap blurred: 3 x 3 places `fill_blur` apart around a point one step farther from
        // the rim, leaving out any nearer than the far side (the near thing stays out of it).
        float cu = u + eye * (found + fill_blur);
        float3 sum = float3(0.0, 0.0, 0.0);
        float n = 0.0;
        [unroll] for (int ty = -1; ty <= 1; ty++) {
            [unroll] for (int tx = -1; tx <= 1; tx++) {
                float2 t = float2(cu + eye * float(tx) * fill_blur, v + float(ty) * fill_blur_v);
                if (shift_at(t.x, t.y) - rim_d <= edge) {
                    sum += saturate(src.SampleLevel(smp, t, 0).rgb);
                    n += 1.0;
                }
            }
        }
        if (n > 0.0) c = sum / n;
    }
    c = encode(look(c, i.pos.xy));
    if (view == 1) {
        // The depth as the eye would use it: white near, black far.
        float g = shift_at(u, v) / max(max_shift, 1e-6);
        c = float3(g, g, g);
        if (dst_srgb != 0) c = to_linear(c);
    }
    return float4(c * edge_fade(i.uv), 1.0);
}
"#;

/// The source holds linear values (the others the title presents with hold encoded ones).
pub(crate) fn is_linear_source(format: DXGI_FORMAT) -> bool {
    format == DXGI_FORMAT_R16G16B16A16_FLOAT
}

/// A plain 2D shader view of `format`.
pub(crate) fn srv_desc(format: DXGI_FORMAT) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
                PlaneSlice: 0,
                ResourceMinLODClamp: 0.0,
            },
        },
    }
}

/// The target encodes what is written to it.
pub(crate) fn is_srgb_target(format: DXGI_FORMAT) -> bool {
    format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB || format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
}

struct Targets {
    /// The runtime's images (ours to draw into between acquire and release).
    images: Vec<ID3D12Resource>,
    heap: ID3D12DescriptorHeap,
    rtv_size: usize,
    format: DXGI_FORMAT,
    width: u32,
    height: u32,
    pso: ID3D12PipelineState,
}

/// How one eye's picture is made from the game's picture and its depth.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stereo {
    /// The move sideways (in widths of the picture) of something at depth 1, for one eye.
    pub k: f32,
    /// The largest move (nearer things are shown at this one's distance).
    pub max_shift: f32,
    /// Places along the row looked at.
    pub steps: u32,
    /// The title's depth is 1 at the near plane.
    pub inverted: bool,
    /// Show the depth instead of the picture (to check it).
    pub show_depth: bool,
    /// The black bar the game leaves at each side of its picture, in widths of the picture: the
    /// depth covers what lies between the two.
    pub bars: f32,
    /// What fills the gap beside a rim: 1 the far side mirrored at the rim, 0 the far side by the
    /// rim repeated.
    pub fill: f32,
    /// The gap's fill taken this far past the rim, in pixels of the eye's picture.
    pub fill_margin_px: f32,
    /// The gap's fill blurred over places this far apart, in pixels of the eye's picture (0: not
    /// blurred).
    pub fill_blur_px: f32,
    /// Alternate-eye stereo is on (`stereo_alternate`): pictures the mod drew for one eye are
    /// shown as they are in that eye and moved the whole way for the other.
    pub alternate: bool,
    /// (0.5.12) Pure alternate eyes (`stereo_alternate_pure`): each eye shows its own newest
    /// picture as it is (the other eye's from `other`), nothing moved by depth.
    pub pure: bool,
    /// (0.5.18) `aim_eye`, slewed (-1 to 1): with a picture from between the eyes, the eye on
    /// this side (+ right) gets less of the parallax (none at 1) and the other more (twice).
    pub aim: f32,
    /// (0.5.19) PureDark AFW (`puredark`, with `pure`): the distance between the two cameras in
    /// metres (0: off).
    pub afw_baseline: f32,
    /// (0.5.99) The game blurs its picture now (its markers, its weapon wheel): what is near runs out
    /// past the edge its depth gives, which `own_other_eye` cuts along.
    pub blurred: bool,
}

pub(crate) struct Renderer {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    vs: Vec<u8>,
    ps: Vec<u8>,
    ps_stereo: Vec<u8>,
    ps_ui: Vec<u8>,
    ps_remember: Vec<u8>,
    vs_fade: Vec<u8>,
    ps_fade: Vec<u8>,
    /// (0.5.140) For the eyes' targets: a fade of the game's over the whole view.
    fade: Option<ID3D12PipelineState>,
    srv_heap: ID3D12DescriptorHeap,
    srv_size: usize,
    allocators: Vec<ID3D12CommandAllocator>,
    /// Per allocator: the card is done with its last list once the read fence reaches this.
    allocator_busy: [u64; ALLOCATORS],
    next_allocator: usize,
    list: ID3D12GraphicsCommandList,
    /// Signalled on `queue` after every draw.
    read_fence: ID3D12Fence,
    last_signalled: u64,
    event: HANDLE,
    /// Source textures of draws the card may not have finished.
    keep: Vec<(u64, ID3D12Resource)>,
    /// The one picture for both eyes (and the flat screen).
    targets: Option<Targets>,
    /// A picture for each eye (left, right).
    eyes: Option<[Targets; 2]>,
    /// The game's interface on a panel of its own.
    ui: Option<Targets>,
    /// (0.5.86) Rows its images have below the interface, for the markers' parts.
    ui_room: u32,
    /// (0.5.95) The markers seen around while they are open.
    memory: Option<Memory>,
    memory_failed: bool,
    held: Option<Held>,
    held_failed: bool,
    /// (0.5.19) PureDark AFW, and the read fence's value after the last list it was recorded in
    /// (the plugin reuses its textures and descriptors: one list at a time on the card).
    afw: crate::afw::Afw,
    afw_busy: u64,
    /// (0.5.62) The other eye made by us (`own_other_eye`): one list at a time too (`afw_busy`).
    own: crate::othereye::OtherEye,
    /// The last stereo draw had its other eye made by PureDark.
    warped: bool,
    /// (0.5.67) The last made picture was `own_other_eye`'s, not PureDark's (for the log).
    own_made: bool,
}

/// (0.5.95) The markers seen, by their direction in the world (`ps_remember`).
struct Memory {
    image: Targets,
    /// Where the camera was when it was last emptied; `None`: the markers are closed.
    place: Option<[f32; 3]>,
}

/// (0.5.180) The panel as it was last drawn from the first eye's interface (`ui_steady`, `held_there`).
struct Held {
    image: Targets,
    /// When it was drawn; `None`: not to be shown.
    at: Option<Instant>,
}

/// What is held is shown for this long: two pictures at the lowest rates. (The tests' software card is slow.)
const HELD_FOR: Duration = Duration::from_millis(if cfg!(test) { 3000 } else { 200 });

const MEMORY_SIZE: (u32, u32) = (4096, 1365);
const MEMORY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
/// The directions are of no use from this far (m) from where they were seen.
const MEMORY_REACH: f32 = 4.0;

/// Descriptors per allocator: the picture, its depth, the other eye's last picture and its depth;
/// then the interface (four times: the table is four wide).
const VIEWS: usize = 12;
/// (0.5.20) Where the PureDark eye's own table starts (after the interface's).
const WARP_TABLE: usize = 8;
/// The table's width.
const TABLE: usize = 4;

/// How the interface is drawn on its panel (`ps_ui`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct UiLook {
    /// 0 premultiplied, 1 straight alpha, 2 inverted alpha.
    pub alpha: u32,
    pub brightness: f32,
    /// (0.5.16) Radius of the hole over the centre reticle, in heights of the picture (0: none).
    pub hide_center: f32,
    /// (0.5.106) A cutscene seen around the head: the game's cinema bars are left out.
    pub no_bars: bool,
    /// (0.5.140) A fade to black is put over the whole view, not only over the panel (0.5.106 had a
    /// black rectangle with the scene still to be seen round it).
    pub fades: bool,
    /// (0.5.86) The markers are open: their parts are drawn too, below (`math::markers_at`).
    pub markers: bool,
    /// (0.5.176) The wrist's parts are drawn too, below (`math::wrist_at`), and what of it is left out of
    /// the panel (`math::OFF_*`).
    pub wrist: bool,
    pub off: u32,
    /// (0.5.180) The prompts that hang on things in the world are shown from one eye only (`Held`).
    pub steady: bool,
    /// (0.5.95) The camera the interface was drawn for, and the tangents of its view (to a side,
    /// up); None: not known, and the markers behind what is written are not shown.
    pub view: Option<(crate::cam::Cam, (f32, f32))>,
}

type SerializeRootSignature = unsafe extern "system" fn(
    *const D3D12_ROOT_SIGNATURE_DESC,
    i32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

fn blob_bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: the blob owns `GetBufferSize` bytes at `GetBufferPointer`.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
            .to_vec()
    }
}

pub(crate) unsafe fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>, String> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let r = D3DCompile(
        source.as_ptr().cast(),
        source.len(),
        s!("vivr_host"),
        None,
        None,
        entry,
        target,
        0,
        0,
        &mut code,
        Some(&mut errors),
    );
    match (r, code) {
        (Ok(()), Some(code)) => Ok(blob_bytes(&code)),
        (r, _) => {
            let text = errors
                .map(|e| String::from_utf8_lossy(&blob_bytes(&e)).into_owned())
                .unwrap_or_default();
            Err(format!(
                "the shader did not compile ({:?}): {}",
                r.err(),
                text.trim()
            ))
        }
    }
}

/// Makes the root signature `desc` describes.
pub(crate) unsafe fn serialize_root(
    device: &ID3D12Device,
    desc: &D3D12_ROOT_SIGNATURE_DESC,
) -> Result<ID3D12RootSignature, String> {
    // Resolved by hand: Darner loads d3d12.dll late and its own way, and this DLL must not pull
    // it in at load time through an import of its own.
    let module =
        GetModuleHandleW(w!("d3d12.dll")).map_err(|e| format!("d3d12.dll is not loaded: {e}"))?;
    let Some(f) = GetProcAddress(module, s!("D3D12SerializeRootSignature")) else {
        return Err("d3d12.dll has no D3D12SerializeRootSignature".into());
    };
    let serialize: SerializeRootSignature = std::mem::transmute(f);
    let mut blob: *mut c_void = std::ptr::null_mut();
    let mut errors: *mut c_void = std::ptr::null_mut();
    let hr = serialize(desc, D3D_ROOT_SIGNATURE_VERSION_1.0, &mut blob, &mut errors);
    if !errors.is_null() {
        drop(ID3DBlob::from_raw(errors));
    }
    if hr.is_err() || blob.is_null() {
        return Err(format!("D3D12SerializeRootSignature: {hr:?}"));
    }
    let blob = ID3DBlob::from_raw(blob);
    device
        .CreateRootSignature(0, &blob_bytes(&blob))
        .map_err(|e| format!("CreateRootSignature: {e}"))
}

/// 32-bit values of the shaders' constants.
const CONSTANTS: usize = 36;
/// Where the look starts in them (`tone` in the shader).
const TONE: usize = 32;

unsafe fn root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature, String> {
    // The game's picture (t0) and its depth (t1); this eye's own last picture (t2) and its depth (t3).
    let range = D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: TABLE as u32,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: 0,
    };
    let params = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: &range,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: CONSTANTS as u32,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
        BorderColor: D3D12_STATIC_BORDER_COLOR_OPAQUE_BLACK,
        MinLOD: 0.0,
        MaxLOD: 0.0,
        ShaderRegister: 0,
        RegisterSpace: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 1,
        pStaticSamplers: &sampler,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    serialize_root(device, &desc)
}

/// How a picture is used for one eye in alternate-eye stereo (`alt` in the shader).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Alt {
    /// From between the eyes: each eye moves it half the way (as without alternation).
    None,
    /// Drawn for this eye: shown as it is.
    Own,
    /// Drawn for the other eye: moved the whole way; the gaps from this eye's own last picture
    /// when there is one (its depth's used size).
    Other(Option<(u32, u32)>),
    /// (0.5.12, pure alternate eyes) This eye's own last picture (`other`, read as hsrc), shown
    /// as it is.
    OwnOld,
    /// (0.5.19) Made by PureDark from the other eye's frame (t2), without the side bars (this
    /// wide, in widths of the picture).
    Warped(f32, bool),
}

/// Which eye (0 left, 1 right) a picture was drawn for, from the mod's stamp (1 left, 2 right).
pub(crate) fn drawn_for(eye: u8) -> Option<usize> {
    match eye {
        1 => Some(0),
        2 => Some(1),
        _ => None,
    }
}

/// How `frame` is used for eye `i` (0 left, 1 right), with `other` the newest picture drawn for
/// the other eye than `frame`'s.
pub(crate) fn alt_of(stereo: &Stereo, frame: &Frame, other: Option<&Frame>, i: usize) -> Alt {
    if !stereo.alternate {
        return Alt::None;
    }
    match drawn_for(frame.eye) {
        None => Alt::None,
        Some(e) if e == i => Alt::Own,
        Some(_)
            if stereo.pure
                && other.is_some_and(|o| {
                    drawn_for(o.eye) == Some(i)
                        && o.width == frame.width
                        && o.height == frame.height
                }) =>
        {
            Alt::OwnOld
        }
        Some(_) => Alt::Other(
            other
                .filter(|o| {
                    drawn_for(o.eye) == Some(i)
                        && o.width == frame.width
                        && o.height == frame.height
                })
                .and_then(|o| o.depth.as_ref().map(|d| d.used)),
        ),
    }
}

/// (0.5.166) The look of the game's picture, for the shaders (`tone`): read again for each picture; the
/// settings file is looked at once a second.
fn tone(cfg: &crate::config::Config) -> [u32; 4] {
    [cfg.contrast, cfg.colour, cfg.shadows, cfg.sharpen].map(f32::to_bits)
}

/// The shader constants of one eye's picture (`eye`: -1 left, +1 right).
fn stereo_constants(
    frame: &Frame,
    target: DXGI_FORMAT,
    size: (u32, u32),
    stereo: &Stereo,
    eye: f32,
    alt: Alt,
) -> [u32; CONSTANTS] {
    let mut c = [0u32; CONSTANTS];
    c[0] = u32::from(is_linear_source(frame.format));
    c[1] = u32::from(is_srgb_target(target));
    // Drawn for the other eye: everything moves twice as far (the whole way between the eyes).
    let scale = match alt {
        Alt::Other(_) => 2.0,
        // (0.5.18) While aiming (`aim_eye`): the aiming eye sees the game's picture unmoved.
        Alt::None => (1.0 - stereo.aim.clamp(-1.0, 1.0) * eye.signum()).max(0.0),
        _ => 1.0,
    };
    match &frame.depth {
        Some(depth) if stereo.k > 0.0 && stereo.max_shift > 0.0 => {
            let steps = stereo.steps.clamp(4, 256);
            let max_shift = stereo.max_shift * scale;
            c[2] = u32::from(stereo.show_depth);
            c[3] = steps;
            c[4] = eye.to_bits();
            c[5] = (stereo.k * scale).to_bits();
            c[6] = max_shift.to_bits();
            // Between two places looked at, a surface seen at a slant gets this much nearer at
            // most; more is the rim of something in front.
            c[7] = (2.0 * max_shift / steps as f32).to_bits();
            c[8] = (depth.used.0 as f32).to_bits();
            c[9] = (depth.used.1 as f32).to_bits();
            c[10] = (if stereo.inverted { 1.0f32 } else { 0.0 }).to_bits();
            c[11] = stereo.bars.clamp(0.0, 0.2).to_bits();
            // Pixels of the eye's picture as parts of its width (and, for the blur, its height).
            let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
            c[12] = stereo.fill.clamp(0.0, 1.0).to_bits();
            c[13] = (stereo.fill_margin_px.max(0.0) / w).to_bits();
            c[14] = (stereo.fill_blur_px.max(0.0) / w).to_bits();
            c[15] = (stereo.fill_blur_px.max(0.0) / h).to_bits();
            match alt {
                Alt::None => {}
                Alt::Own => c[16] = 1f32.to_bits(),
                Alt::OwnOld => c[16] = 3f32.to_bits(),
                Alt::Warped(..) => {}
                Alt::Other(hist) => {
                    c[16] = 2f32.to_bits();
                    if let Some((hw, hh)) = hist {
                        c[17] = 1f32.to_bits();
                        c[18] = (hw as f32).to_bits();
                        c[19] = (hh as f32).to_bits();
                    }
                }
            }
        }
        _ => {
            // No depth: nothing moves (t1 is the picture itself, read as far away everywhere).
            c[3] = 1;
            c[4] = eye.to_bits();
            c[5] = 0f32.to_bits();
            c[6] = 0.001f32.to_bits();
            c[7] = 1f32.to_bits();
            c[8] = 1f32.to_bits();
            c[9] = 1f32.to_bits();
            c[10] = 1f32.to_bits();
            c[12] = 1f32.to_bits();
        }
    }
    if let Alt::Warped(bars, own_old) = alt {
        c[16] = 4f32.to_bits();
        // (0.5.21) hist_used_x (18): the bar; hist_used_y (19): there is an own last picture.
        // (0.5.19/0.5.20 put them one place too early: 0.5.19 stretched the picture over the
        // bars, 0.5.20 drew black.)
        c[18] = bars.clamp(0.0, 0.2).to_bits();
        c[19] = (if own_old { 1f32 } else { 0.0 }).to_bits();
    }
    c
}

impl Renderer {
    /// A queue of its own on the game's device, and everything that does not depend on the
    /// headset's swapchain.
    pub(crate) unsafe fn new(device: &ID3D12Device) -> Result<Renderer, String> {
        let e = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                Priority: D3D12_COMMAND_QUEUE_PRIORITY_NORMAL.0,
                Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
                NodeMask: 0,
            })
            .map_err(e("CreateCommandQueue"))?;
        if let Some(kind) = crate::config::get().reflex_queue {
            crate::oob::notify(&queue, kind);
        }
        let root = root_signature(device)?;
        // (0.5.17) The edge fade goes in as a #define (the shaders are made once a session).
        let cfg = crate::config::get();
        let source = format!(
            "#define EDGE_FADE {:.4}\n#define DEPTH_NEAREST {}\n#define FINE_FILTER {}\n#define RADAR_WIDE {:.4}\n#define RADAR_OVER {:.4}\n#define CORNER_LOW {:.4}\n{SHADER}",
            cfg.edge_fade,
            u32::from(cfg.stereo_depth_nearest),
            u32::from(cfg.fine_filter),
            crate::math::RADAR_WIDE,
            crate::math::RADAR_OVER,
            crate::math::CORNER_LOW
        );
        let vs = compile(&source, s!("vs"), s!("vs_5_0"))?;
        let ps = compile(&source, s!("ps"), s!("ps_5_0"))?;
        let ps_stereo = compile(&source, s!("ps_stereo"), s!("ps_5_0"))?;
        let ps_ui = compile(&source, s!("ps_ui"), s!("ps_5_0"))?;
        let ps_remember = compile(&source, s!("ps_remember"), s!("ps_5_0"))?;
        let vs_fade = compile(&source, s!("vs_fade"), s!("vs_5_0"))?;
        let ps_fade = compile(&source, s!("ps_fade"), s!("ps_5_0"))?;
        let srv_heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (ALLOCATORS * VIEWS) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .map_err(e("CreateDescriptorHeap"))?;
        let srv_size = device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        let mut allocators = Vec::new();
        for _ in 0..ALLOCATORS {
            allocators.push(
                device
                    .CreateCommandAllocator::<ID3D12CommandAllocator>(
                        D3D12_COMMAND_LIST_TYPE_DIRECT,
                    )
                    .map_err(e("CreateCommandAllocator"))?,
            );
        }
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocators[0], None)
            .map_err(e("CreateCommandList"))?;
        list.Close().map_err(e("Close"))?;
        let read_fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .map_err(e("CreateFence"))?;
        let event = CreateEventW(None, false, false, None).map_err(e("CreateEventW"))?;
        Ok(Renderer {
            device: device.clone(),
            queue,
            root,
            vs,
            ps,
            ps_stereo,
            ps_ui,
            ps_remember,
            vs_fade,
            ps_fade,
            fade: None,
            srv_heap,
            srv_size,
            allocators,
            allocator_busy: [0; ALLOCATORS],
            next_allocator: 0,
            list,
            read_fence,
            last_signalled: 0,
            event,
            keep: Vec::new(),
            targets: None,
            eyes: None,
            ui: None,
            ui_room: 0,
            memory: None,
            memory_failed: false,
            held: None,
            held_failed: false,
            afw: crate::afw::Afw::new(),
            afw_busy: 0,
            own: Default::default(),
            warped: false,
            own_made: false,
        })
    }

    pub(crate) fn queue(&self) -> &ID3D12CommandQueue {
        &self.queue
    }

    pub(crate) fn read_fence(&self) -> &ID3D12Fence {
        &self.read_fence
    }

    /// Views and a pipeline for the images of one headset swapchain (`raw`: `ID3D12Resource`
    /// pointers the runtime owns), drawn with the pixel shader `ps`.
    unsafe fn make_targets(
        &self,
        raw: &[*mut c_void],
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
        ps: &[u8],
    ) -> Result<Targets, String> {
        let e = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let mut images = Vec::new();
        for p in raw {
            let Some(res) = ID3D12Resource::from_raw_borrowed(p) else {
                return Err("the runtime gave a null swapchain image".into());
            };
            images.push(res.clone());
        }
        let heap: ID3D12DescriptorHeap = self
            .device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: images.len().max(1) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
            .map_err(e("CreateDescriptorHeap (targets)"))?;
        let rtv_size = self
            .device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV)
            as usize;
        let start = heap.GetCPUDescriptorHandleForHeapStart();
        for (i, image) in images.iter().enumerate() {
            // The format is given: runtimes make their images typeless.
            let desc = D3D12_RENDER_TARGET_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_RTV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            self.device.CreateRenderTargetView(
                image,
                Some(&desc),
                D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start.ptr + i * rtv_size,
                },
            );
        }

        let pso = self
            .pipeline(format, &self.vs, ps, false)
            .map_err(e("CreateGraphicsPipelineState"))?;

        Ok(Targets {
            images,
            heap,
            rtv_size,
            format,
            width,
            height,
            pso,
        })
    }

    /// A pipeline that draws into images of `format`; `over`: blended over what is there, by its
    /// alpha (premultiplied).
    unsafe fn pipeline(
        &self,
        format: DXGI_FORMAT,
        vs: &[u8],
        ps: &[u8],
        over: bool,
    ) -> windows::core::Result<ID3D12PipelineState> {
        let mut pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            // SAFETY: a copy of the pointer without a reference of its own, never dropped.
            pRootSignature: ManuallyDrop::new(std::mem::transmute_copy(&self.root)),
            VS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: vs.as_ptr().cast(),
                BytecodeLength: vs.len(),
            },
            PS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: ps.as_ptr().cast(),
                BytecodeLength: ps.len(),
            },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        pso_desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: over.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        pso_desc.RTVFormats[0] = format;
        self.device.CreateGraphicsPipelineState(&pso_desc)
    }

    /// The headset swapchain's images for the one picture both eyes share.
    pub(crate) unsafe fn set_targets(
        &mut self,
        raw: &[*mut c_void],
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.clear_targets();
        self.targets = Some(self.make_targets(raw, format, width, height, &self.ps)?);
        Ok(())
    }

    /// The images of the two swapchains (left, right) of the stereo picture.
    pub(crate) unsafe fn set_eye_targets(
        &mut self,
        raw: [&[*mut c_void]; 2],
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.clear_eye_targets();
        let left = self.make_targets(raw[0], format, width, height, &self.ps_stereo)?;
        let right = self.make_targets(raw[1], format, width, height, &self.ps_stereo)?;
        self.fade = match self.pipeline(format, &self.vs_fade, &self.ps_fade, true) {
            Ok(p) => Some(p),
            Err(e) => {
                log!("headset: fades stay on the panel: {e}");
                None
            }
        };
        self.eyes = Some([left, right]);
        Ok(())
    }

    /// The images of the interface panel's swapchain.
    pub(crate) unsafe fn set_ui_targets(
        &mut self,
        raw: &[*mut c_void],
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
        room: u32,
    ) -> Result<(), String> {
        self.clear_ui_targets();
        self.ui_room = room;
        self.ui = Some(self.make_targets(raw, format, width, height, &self.ps_ui)?);
        Ok(())
    }

    pub(crate) fn clear_ui_targets(&mut self) {
        if self.ui.is_some() {
            let idle = self.wait_idle(500);
            self.ui = None;
            let held = self.held.take();
            if !idle {
                // Rather leaked than freed under the card.
                std::mem::forget(held);
            }
        }
    }

    /// Lets go of the headset swapchain's images (before that swapchain is destroyed).
    pub(crate) fn clear_targets(&mut self) {
        if self.targets.is_some() {
            self.wait_idle(500);
            self.targets = None;
        }
    }

    pub(crate) fn clear_eye_targets(&mut self) {
        if self.eyes.is_some() {
            self.wait_idle(500);
            self.eyes = None;
        }
    }

    fn completed(&self) -> u64 {
        // SAFETY: a plain call on a live fence.
        unsafe { self.read_fence.GetCompletedValue() }
    }

    /// A draw can be recorded now (an allocator the card has finished with is free).
    pub(crate) fn ready(&mut self) -> bool {
        let done = self.completed();
        self.keep.retain(|(value, _)| *value > done);
        (self.targets.is_some() || self.eyes.is_some())
            && self.allocator_busy[self.next_allocator] <= done
    }

    /// Draws `frame` into image `index` of the targets, after the present side's copy into it
    /// (`copy_fence` at the frame's value) is done on the card; `value`: what the read fence is
    /// signalled with afterwards, in every case (the present side waits for it before it writes
    /// that texture again).
    /// With `ui` (image index of the panel's swapchain, and how it looks), the frame's interface
    /// is drawn into the panel too, in the same list.
    pub(crate) unsafe fn draw(
        &mut self,
        index: usize,
        frame: &Frame,
        ui: Option<(usize, UiLook)>,
        copy_fence: &ID3D12Fence,
        value: u64,
    ) -> Result<(), String> {
        let recorded = self
            .record(index, frame)
            .and_then(|()| self.record_ui(frame, ui));
        let recorded = recorded.and_then(|()| self.list.Close());
        self.submit(recorded, frame, copy_fence, value)
    }

    /// Draws `frame` as a picture for each eye into the images `indices` (left, right) of the eye
    /// targets, each eye seeing nearer things moved sideways by `stereo` and the frame's depth
    /// (without depth: the same picture for both). Fences as in `draw`.
    /// `other`: the newest picture drawn for the other eye than `frame`'s (alternate-eye stereo;
    /// its copy is done on the card, it is older than `frame`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_stereo(
        &mut self,
        indices: [usize; 2],
        frame: &Frame,
        other: Option<&Frame>,
        stereo: &Stereo,
        ui: Option<(usize, UiLook)>,
        copy_fence: &ID3D12Fence,
        value: u64,
    ) -> Result<(), String> {
        let other = other.filter(|_| stereo.alternate);
        self.warped = false;
        let recorded = self
            .record_stereo(indices, frame, other, stereo)
            .and_then(|()| self.record_ui(frame, ui));
        if recorded.is_ok() {
            self.record_fade(indices, frame, ui);
        }
        let recorded = recorded.and_then(|()| self.list.Close());
        let result = self.submit(recorded, frame, copy_fence, value);
        if self.warped {
            // (Signalled in every case, so a failed submit cannot keep PureDark waiting.)
            self.afw_busy = value;
            if result.is_err() {
                self.warped = false;
            }
        }
        if result.is_ok() {
            if let Some(o) = other {
                self.keep.push((value, o.tex.clone()));
                if let Some(depth) = &o.depth {
                    self.keep.push((value, depth.tex.clone()));
                }
            }
        }
        result
    }

    unsafe fn submit(
        &mut self,
        recorded: windows::core::Result<()>,
        frame: &Frame,
        copy_fence: &ID3D12Fence,
        value: u64,
    ) -> Result<(), String> {
        let mut result = recorded.map_err(|e| format!("recording the draw: {e}"));
        if result.is_ok() {
            match self.list.cast::<ID3D12CommandList>() {
                Ok(list) => {
                    if let Err(e) = self.queue.Wait(copy_fence, frame.fence_value) {
                        result = Err(format!("ID3D12CommandQueue::Wait: {e}"));
                    } else {
                        self.queue.ExecuteCommandLists(&[Some(list)]);
                        self.allocator_busy[self.next_allocator] = value;
                        self.next_allocator = (self.next_allocator + 1) % ALLOCATORS;
                        self.keep.push((value, frame.tex.clone()));
                        if let Some(depth) = &frame.depth {
                            self.keep.push((value, depth.tex.clone()));
                            if let Some(motion) = &depth.motion {
                                self.keep.push((value, motion.clone()));
                            }
                        }
                        if let Some(ui) = &frame.ui {
                            self.keep.push((value, ui.tex.clone()));
                        }
                    }
                }
                Err(e) => result = Err(format!("the command list: {e}")),
            }
        }
        match self.queue.Signal(&self.read_fence, value) {
            Ok(()) => self.last_signalled = value,
            Err(e) => result = result.and(Err(format!("ID3D12CommandQueue::Signal: {e}"))),
        }
        result
    }

    /// Resets the list on the next allocator and puts the frame's picture (t0) and its depth
    /// (t1; without one, the picture again), and `other`'s picture (t2) and depth (t3; without
    /// them, the frame's again) into that allocator's first four descriptors.
    unsafe fn begin(
        &self,
        pso: &ID3D12PipelineState,
        frame: &Frame,
        other: Option<&Frame>,
    ) -> windows::core::Result<()> {
        let a = self.next_allocator;
        let allocator = &self.allocators[a];
        allocator.Reset()?;
        self.list.Reset(allocator, pso)?;
        let list = &self.list;

        let mut srv_cpu = self.srv_heap.GetCPUDescriptorHandleForHeapStart();
        srv_cpu.ptr += a * VIEWS * self.srv_size;
        let mut srv_gpu = self.srv_heap.GetGPUDescriptorHandleForHeapStart();
        srv_gpu.ptr += (a * VIEWS * self.srv_size) as u64;
        let view = |format: DXGI_FORMAT| srv_desc(format);
        self.device
            .CreateShaderResourceView(&frame.tex, Some(&view(frame.format)), srv_cpu);
        let second = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: srv_cpu.ptr + self.srv_size,
        };
        match &frame.depth {
            Some(depth) => self.device.CreateShaderResourceView(
                &depth.tex,
                Some(&view(DXGI_FORMAT_R32_FLOAT)),
                second,
            ),
            None => {
                self.device
                    .CreateShaderResourceView(&frame.tex, Some(&view(frame.format)), second)
            }
        }
        let third = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: srv_cpu.ptr + 2 * self.srv_size,
        };
        let fourth = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: srv_cpu.ptr + 3 * self.srv_size,
        };
        let hist = other.unwrap_or(frame);
        self.device
            .CreateShaderResourceView(&hist.tex, Some(&view(hist.format)), third);
        match (&hist.depth, &frame.depth) {
            (Some(depth), _) | (None, Some(depth)) => self.device.CreateShaderResourceView(
                &depth.tex,
                Some(&view(DXGI_FORMAT_R32_FLOAT)),
                fourth,
            ),
            (None, None) => {
                self.device
                    .CreateShaderResourceView(&frame.tex, Some(&view(frame.format)), fourth)
            }
        }
        list.SetGraphicsRootSignature(&self.root);
        list.SetDescriptorHeaps(&[Some(self.srv_heap.clone())]);
        list.SetGraphicsRootDescriptorTable(0, srv_gpu);
        list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        Ok(())
    }

    /// One triangle over the whole of image `index` of `t`, with `constants`.
    unsafe fn fill(&self, t: &Targets, index: usize, constants: &[u32; CONSTANTS]) {
        let all = [0, 0, t.width as i32, t.height as i32];
        self.fill_part(t, index, constants, all);
    }

    /// Only `at` of the image (pixels: left, top, width, height).
    unsafe fn fill_part(
        &self,
        t: &Targets,
        index: usize,
        constants: &[u32; CONSTANTS],
        at: [i32; 4],
    ) {
        let list = &self.list;
        let rtv = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: t.heap.GetCPUDescriptorHandleForHeapStart().ptr + index * t.rtv_size,
        };
        list.SetGraphicsRoot32BitConstants(1, CONSTANTS as u32, constants.as_ptr().cast(), 0);
        list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: at[0] as f32,
            TopLeftY: at[1] as f32,
            Width: at[2] as f32,
            Height: at[3] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        list.RSSetScissorRects(&[RECT {
            left: at[0],
            top: at[1],
            right: at[0] + at[2],
            bottom: at[1] + at[3],
        }]);
        // The image is handed over as a render target and goes back as one (XR_KHR_D3D12_enable).
        list.OMSetRenderTargets(1, Some(&rtv), false, None);
        list.DrawInstanced(3, 1, 0, 0);
    }

    unsafe fn record(&mut self, index: usize, frame: &Frame) -> windows::core::Result<()> {
        let Some(t) = self.targets.as_ref() else {
            return Err(windows::core::Error::empty());
        };
        if index >= t.images.len() {
            return Err(windows::core::Error::empty());
        }
        self.begin(&t.pso, frame, None)?;
        let mut constants = [0u32; CONSTANTS];
        constants[0] = u32::from(is_linear_source(frame.format));
        constants[1] = u32::from(is_srgb_target(t.format));
        constants[TONE..].copy_from_slice(&tone(&crate::config::get()));
        self.fill(t, index, &constants);
        Ok(())
    }

    /// A picture of our own to draw into and read, empty.
    unsafe fn make_own(
        &self,
        format: DXGI_FORMAT,
        (width, height): (u32, u32),
        ps: &[u8],
    ) -> Result<Targets, String> {
        let mut tex: Option<ID3D12Resource> = None;
        self.device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Alignment: 0,
                    Width: u64::from(width),
                    Height: height,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                },
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                Some(&D3D12_CLEAR_VALUE {
                    Format: format,
                    Anonymous: D3D12_CLEAR_VALUE_0 { Color: [0.0; 4] },
                }),
                &mut tex,
            )
            .map_err(|e| format!("CreateCommittedResource: {e}"))?;
        let tex = tex.ok_or("CreateCommittedResource gave nothing")?;
        self.make_targets(&[tex.as_raw()], format, width, height, ps)
    }

    /// Makes the markers' memory, empty.
    unsafe fn make_memory(&self) -> Result<Memory, String> {
        Ok(Memory {
            image: self.make_own(MEMORY_FORMAT, MEMORY_SIZE, &self.ps_remember)?,
            place: None,
        })
    }

    /// Whether this frame's interface is to be held for the other eye's (first), or what is held is to be
    /// shown instead of it (second).
    unsafe fn use_held(&mut self, look: &UiLook, eye: u8) -> (bool, bool) {
        let size = self.ui.as_ref().map(|t| (t.format, (t.width, t.height)));
        let (true, 1 | 2, Some((format, size))) = (look.steady && !look.markers, eye, size) else {
            if let Some(h) = self.held.as_mut() {
                h.at = None;
            }
            return (false, false);
        };
        if self.held.is_none() && !self.held_failed {
            match self.make_own(format, size, &self.ps_ui) {
                Ok(image) => {
                    log!("headset: the prompts in the world are shown from one eye only, they keep still (ui_steady)");
                    self.held = Some(Held { image, at: None });
                }
                Err(e) => {
                    self.held_failed = true;
                    log!("headset: the prompts in the world may jump between the eyes: {e}");
                }
            }
        }
        let Some(h) = self.held.as_mut() else {
            return (false, false);
        };
        if eye == 1 {
            h.at = Some(Instant::now());
            return (true, false);
        }
        (false, h.at.is_some_and(|t| t.elapsed() < HELD_FOR))
    }

    /// Whether the markers are remembered now, seen from `view`; and whether the memory is to be
    /// emptied first (just opened, or gone far).
    unsafe fn use_memory(&mut self, look: &UiLook) -> (bool, bool) {
        let seen = look
            .view
            .filter(|(c, t)| look.markers && c.sane() && t.0 > 0.1 && t.1 > 0.1);
        let Some((cam, _)) = seen else {
            if let Some(m) = self.memory.as_mut().filter(|_| !look.markers) {
                m.place = None;
            }
            return (false, false);
        };
        if self.memory.is_none() && !self.memory_failed {
            match self.make_memory() {
                Ok(m) => self.memory = Some(m),
                Err(e) => {
                    self.memory_failed = true;
                    log!("headset: the markers are not remembered: {e}");
                }
            }
        }
        let Some(m) = self.memory.as_mut() else {
            return (false, false);
        };
        let at = [cam.m[12], cam.m[13], cam.m[14]];
        let near = m
            .place
            .is_some_and(|p| crate::cuts::distance(p, at) < MEMORY_REACH);
        if !near {
            m.place = Some(at);
        }
        (true, !near)
    }

    /// The frame's interface into image `ui.0` of the panel's targets, in the open list (after
    /// `begin`, which put the views of the allocator in use in place).
    unsafe fn record_ui(
        &mut self,
        frame: &Frame,
        ui: Option<(usize, UiLook)>,
    ) -> windows::core::Result<()> {
        let (remember, empty) = match ui {
            Some((_, look)) if frame.ui.is_some() && self.ui_room > 0 => self.use_memory(&look),
            _ => (false, false),
        };
        let (hold, show_held) = match ui {
            Some((_, look)) if frame.ui.is_some() => self.use_held(&look, frame.eye),
            _ => (false, false),
        };
        let memory = self.memory.as_ref().filter(|_| remember);
        let held = self.held.as_ref().filter(|_| hold || show_held);
        let (Some((index, look)), Some(src), Some(t)) = (ui, frame.ui.as_ref(), self.ui.as_ref())
        else {
            return Ok(());
        };
        if index >= t.images.len() {
            return Err(windows::core::Error::empty());
        }
        let a = self.next_allocator;
        let cpu = self.srv_heap.GetCPUDescriptorHandleForHeapStart().ptr
            + (a * VIEWS + TABLE) * self.srv_size;
        let desc = srv_desc(src.format);
        let memory_desc = srv_desc(MEMORY_FORMAT);
        let held_desc = srv_desc(t.format);
        for k in 0..TABLE {
            // (0.5.95) The markers' memory is t2.
            let (tex, desc) = match memory {
                Some(m) if k == 2 => (&m.image.images[0], &memory_desc),
                _ => match held {
                    // (Never with the markers. Not while it is drawn into.)
                    Some(h) if k == 2 && show_held => (&h.image.images[0], &held_desc),
                    _ => (&src.tex, &desc),
                },
            };
            self.device.CreateShaderResourceView(
                tex,
                Some(desc),
                D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: cpu + k * self.srv_size,
                },
            );
        }
        let gpu = self.srv_heap.GetGPUDescriptorHandleForHeapStart().ptr
            + ((a * VIEWS + TABLE) * self.srv_size) as u64;
        self.list.SetPipelineState(&t.pso);
        self.list
            .SetGraphicsRootDescriptorTable(0, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu });
        let mut constants = [0u32; CONSTANTS];
        constants[0] = u32::from(is_linear_source(src.format));
        constants[1] = u32::from(is_srgb_target(t.format));
        constants[2] = look.alpha.min(2);
        // (1 to 3: the markers' parts, below.)
        constants[3] = if look.no_bars { 4 } else { 0 };
        // (Only once the eyes' pictures can take it.)
        let fades = look.fades && self.eyes.is_some() && self.fade.is_some();
        constants[10] = f32::from(u8::from(fades)).to_bits();
        constants[5] = look.brightness.clamp(0.2, 3.0).to_bits();
        constants[6] = look.hide_center.clamp(0.0, 0.2).to_bits();
        let whole = crate::math::card_part(crate::math::UI_SHAPE);
        let card = crate::math::card_part(src.shape);
        let rows = crate::math::markers_rows(src.shape);
        for (to, v) in constants[8..10].iter_mut().zip(rows) {
            *to = v.to_bits();
        }
        constants[12] = ((card[3] - card[1]) / (whole[3] - whole[1])).to_bits();
        // (Its parts are below: without room there, all of it stays.)
        let room = self.ui_room >= crate::math::markers_room(t.height);
        let off = if room { look.off } else { 0 };
        constants[4] = (off as f32).to_bits();
        let own = [0, 0, t.width as i32, t.height as i32];
        constants[7] = f32::from(u8::from(show_held)).to_bits();
        self.fill_part(t, index, &constants, own);
        constants[7] = 0;
        if let Some(h) = held.filter(|_| hold) {
            let tex = &h.image.images[0];
            let (read, write) = (
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            self.list
                .ResourceBarrier(&[crate::capture::transition(tex, read, write)]);
            self.fill_part(&h.image, 0, &constants, own);
            self.list
                .ResourceBarrier(&[crate::capture::transition(tex, write, read)]);
        }
        constants[4] = 0;
        if self.ui_room == 0 {
            return Ok(());
        }
        // Below it: empty, or the markers' parts.
        let rtv = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: t.heap.GetCPUDescriptorHandleForHeapStart().ptr + index * t.rtv_size,
        };
        let below = RECT {
            left: 0,
            top: t.height as i32,
            right: t.width as i32,
            bottom: (t.height + self.ui_room) as i32,
        };
        self.list
            .ClearRenderTargetView(rtv, &[0.0; 4], Some(&[below]));
        if look.wrist && self.ui_room >= crate::math::markers_room(t.height) {
            let parts = crate::math::wrist_at(t.width, t.height, src.shape);
            for (n, (at, part)) in parts.into_iter().zip(crate::math::WRIST_PARTS).enumerate() {
                let part = crate::math::part_in(part, src.shape);
                for (to, v) in constants[16..20].iter_mut().zip(part) {
                    *to = v.to_bits();
                }
                constants[3] = n as u32 + 5;
                self.fill_part(t, index, &constants, at);
            }
        }
        if look.markers {
            for (to, v) in constants[16..20].iter_mut().zip(card) {
                *to = v.to_bits();
            }
            if let (Some(m), Some((cam, tan))) = (memory, look.view) {
                let rows = [(0, tan.0), (4, tan.1), (8, 1.0)];
                for (to, (row, last)) in constants[20..32].chunks_exact_mut(4).zip(rows) {
                    let v = [cam.m[row], cam.m[row + 1], cam.m[row + 2], last];
                    for (to, v) in to.iter_mut().zip(v) {
                        *to = v.to_bits();
                    }
                }
                let tex = &m.image.images[0];
                let (read, write) = (
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                );
                self.list
                    .ResourceBarrier(&[crate::capture::transition(tex, read, write)]);
                if empty {
                    let all = m.image.heap.GetCPUDescriptorHandleForHeapStart();
                    self.list.ClearRenderTargetView(all, &[0.0; 4], None);
                }
                self.list.SetPipelineState(&m.image.pso);
                self.fill(&m.image, 0, &constants);
                self.list
                    .ResourceBarrier(&[crate::capture::transition(tex, write, read)]);
                self.list.SetPipelineState(&t.pso);
            }
            let parts = crate::math::markers_at(t.width, t.height, src.shape);
            for (n, at) in parts.into_iter().enumerate() {
                constants[3] = n as u32 + 1;
                self.fill_part(t, index, &constants, at);
            }
        }
        Ok(())
    }

    /// (0.5.140) The game's fade to black over both eyes' pictures, after `record_ui` (whose views
    /// of the interface it uses), and the black of its newest picture, for both alike.
    unsafe fn record_fade(&self, indices: [usize; 2], frame: &Frame, ui: Option<(usize, UiLook)>) {
        let (Some(pso), Some(eyes)) = (&self.fade, &self.eyes) else {
            return;
        };
        let interface = ui
            .map(|(_, look)| look)
            .filter(|l| l.fades && frame.ui.is_some() && self.ui.is_some());
        self.list.SetPipelineState(pso);
        let passes = [
            interface.map(|look| (TABLE, 0, look.alpha.min(2))),
            Some((0, 5, 0)),
        ];
        for (table, steps, alpha) in passes.into_iter().flatten() {
            self.list.SetGraphicsRootDescriptorTable(
                0,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.srv_heap.GetGPUDescriptorHandleForHeapStart().ptr
                        + ((self.next_allocator * VIEWS + table) * self.srv_size) as u64,
                },
            );
            for (t, index) in eyes.iter().zip(indices) {
                let mut constants = [0u32; CONSTANTS];
                constants[1] = u32::from(is_srgb_target(t.format));
                constants[2] = alpha;
                constants[3] = steps;
                self.fill(t, index, &constants);
            }
        }
    }

    unsafe fn record_stereo(
        &mut self,
        indices: [usize; 2],
        frame: &Frame,
        other: Option<&Frame>,
        stereo: &Stereo,
    ) -> windows::core::Result<()> {
        let Some(eyes) = self.eyes.as_ref() else {
            return Err(windows::core::Error::empty());
        };
        if indices[0] >= eyes[0].images.len() || indices[1] >= eyes[1].images.len() {
            return Err(windows::core::Error::empty());
        }
        self.begin(&eyes[0].pso, frame, other)?;
        let warped = self.warp(frame, other, stereo);
        let Some(eyes) = self.eyes.as_ref() else {
            return Err(windows::core::Error::empty());
        };
        let a = self.next_allocator;
        let table = |k: usize| D3D12_GPU_DESCRIPTOR_HANDLE {
            ptr: self.srv_heap.GetGPUDescriptorHandleForHeapStart().ptr
                + ((a * VIEWS + k) * self.srv_size) as u64,
        };
        let tone = tone(&crate::config::get());
        for (i, t) in eyes.iter().enumerate() {
            self.list.SetPipelineState(&t.pso);
            let alt = match &warped {
                Some((e, w, own_old)) if *e != i => {
                    // (0.5.20) Its own table: t0 its last real picture, t1 the plugin's coverage.
                    self.list
                        .SetGraphicsRootDescriptorTable(0, table(WARP_TABLE));
                    Alt::Warped(w.bars, *own_old)
                }
                _ => {
                    self.list.SetGraphicsRootDescriptorTable(0, table(0));
                    alt_of(stereo, frame, other, i)
                }
            };
            let mut constants = stereo_constants(
                frame,
                t.format,
                (t.width, t.height),
                stereo,
                if i == 0 { -1.0 } else { 1.0 },
                alt,
            );
            constants[TONE..].copy_from_slice(&tone);
            self.fill(t, indices[i], &constants);
        }
        Ok(())
    }

    /// (0.5.19) The last stereo draw's other eye was made by PureDark.
    pub(crate) fn warped(&self) -> bool {
        self.warped
    }

    /// (0.5.67) Who made the last picture of the other eye.
    pub(crate) fn maker(&self) -> &'static str {
        if self.own_made {
            "own_other_eye"
        } else {
            "puredark"
        }
    }

    /// (0.5.19) PureDark AFW, in the open list after `begin`: the eye `frame` was not drawn for
    /// gets the plugin's picture as t2 (the views and state `begin` set are put back after the
    /// plugin's passes). None: not used for this frame.
    unsafe fn warp(
        &mut self,
        frame: &Frame,
        other: Option<&Frame>,
        stereo: &Stereo,
    ) -> Option<(usize, crate::afw::Warped, bool)> {
        let cfg = crate::config::get();
        if !cfg.own_other_eye && self.completed() >= self.afw_busy {
            self.own.rest();
        }
        if !(stereo.pure && stereo.afw_baseline > 0.0) {
            return None;
        }
        let e = drawn_for(frame.eye)?;
        // One list with the plugin's work on the card at a time (a short wait, else not now).
        if !self.wait_for(self.afw_busy, 20) {
            crate::afw::REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return None;
        }
        let mut warped = None;
        // (0.5.99) In a blurred picture the plugin goes first, and ours only without it. (0.5.101) It
        // makes the first one too: it stands still for 0.7 s when it starts, seen in the middle of a
        // game otherwise.
        let plugin_first =
            cfg.own_other_eye && cfg.puredark && (stereo.blurred || !self.afw.at_work());
        if plugin_first {
            warped = self.afw.record(
                &self.device,
                &self.queue,
                &self.list,
                frame,
                other,
                stereo.bars,
                stereo.afw_baseline,
            );
        }
        let mut own_made = false;
        if cfg.own_other_eye && warped.is_none() {
            warped = self.own.record(
                &self.device,
                &self.list,
                frame,
                other,
                stereo.bars,
                stereo.afw_baseline,
            );
            own_made = warped.is_some();
        }
        if warped.is_none() && cfg.puredark && !plugin_first {
            warped = self.afw.record(
                &self.device,
                &self.queue,
                &self.list,
                frame,
                other,
                stereo.bars,
                stereo.afw_baseline,
            );
        }
        // The plugin set its own heaps and signatures: `begin`'s again.
        let a = self.next_allocator;
        let mut srv_gpu = self.srv_heap.GetGPUDescriptorHandleForHeapStart();
        srv_gpu.ptr += (a * VIEWS * self.srv_size) as u64;
        let mut own_old = false;
        if let Some(w) = &warped {
            // (0.5.20) The warped eye's table: t0 its own last real picture (`other`, drawn for
            // that eye, same size) or the frame, t1 the plugin's coverage (its alpha read as red),
            // t2 the plugin's picture, t3 the coverage again.
            let base = self.srv_heap.GetCPUDescriptorHandleForHeapStart().ptr
                + (a * VIEWS + WARP_TABLE) * self.srv_size;
            let at = |k: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: base + k * self.srv_size,
            };
            let old = other.filter(|o| {
                drawn_for(o.eye) == Some(1 - e)
                    && o.width == frame.width
                    && o.height == frame.height
            });
            let first = old.unwrap_or(frame);
            self.device
                .CreateShaderResourceView(&first.tex, Some(&srv_desc(first.format)), at(0));
            let coverage = w.raw.as_ref().unwrap_or(&w.tex);
            let mut alpha = srv_desc(w.format);
            // D3D12_ENCODE_SHADER_4_COMPONENT_MAPPING(3, 3, 3, 3): every component reads alpha.
            alpha.Shader4ComponentMapping = 3 | (3 << 3) | (3 << 6) | (3 << 9) | (1 << 12);
            self.device
                .CreateShaderResourceView(coverage, Some(&alpha), at(1));
            self.device
                .CreateShaderResourceView(&w.tex, Some(&srv_desc(w.format)), at(2));
            self.device
                .CreateShaderResourceView(coverage, Some(&alpha), at(3));
            // (0.5.24) Filled and checked by the plugin's pass: shown as it is.
            own_old = old.is_some() && w.raw.is_some() && !w.checked;
            self.warped = true;
            self.own_made = own_made;
        }
        self.list.SetGraphicsRootSignature(&self.root);
        self.list.SetDescriptorHeaps(&[Some(self.srv_heap.clone())]);
        self.list.SetGraphicsRootDescriptorTable(0, srv_gpu);
        self.list
            .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        warped.map(|w| (e, w, own_old))
    }

    /// Waits (at most `ms`) until the card has got to `value` of our fence. Returns whether it has.
    fn wait_for(&self, value: u64, ms: u32) -> bool {
        if self.completed() >= value {
            return true;
        }
        // SAFETY: plain calls on live objects; the event is ours.
        unsafe {
            // (0.5.62) A wait before this one that gave up leaves its event to come: put out first,
            // and what counts is the fence.
            let _ = ResetEvent(self.event);
            self.read_fence
                .SetEventOnCompletion(value, self.event)
                .is_ok()
                && WaitForSingleObject(self.event, ms) == WAIT_OBJECT_0
                && self.completed() >= value
        }
    }

    /// Waits (at most `ms`) until the card has finished every draw sent. Returns whether it has.
    pub(crate) fn wait_idle(&mut self, ms: u32) -> bool {
        if !self.wait_for(self.last_signalled, ms) {
            log!("headset: the card did not finish the last draw in {ms} ms");
            return false;
        }
        self.keep.clear();
        true
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if !self.wait_idle(1000) {
            // Rather leaked than freed under the card.
            for (_, tex) in self.keep.drain(..) {
                std::mem::forget(tex);
            }
            if let Some(t) = self.targets.take() {
                std::mem::forget(t);
            }
            if let Some(t) = self.eyes.take() {
                std::mem::forget(t);
            }
            if let Some(t) = self.ui.take() {
                std::mem::forget(t);
            }
            std::mem::forget(self.memory.take());
            std::mem::forget(self.held.take());
            std::mem::forget(std::mem::take(&mut self.own));
            std::mem::forget(std::mem::replace(&mut self.afw, crate::afw::Afw::new()));
        }
        // SAFETY: the event is ours and no longer waited on.
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

/// Checks of the stereo picture on this PC's card, without the game or a headset.
///
/// `cargo test --release stereo_offline -- --ignored --nocapture` draws both eyes' pictures from
/// a dump of the game (`dump.rs`; folder in `VR_DUMP`) or, without one, from a made-up scene, and
/// writes them as BMP files into the folder in `VR_OUT`.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::depth::Depth;
    use std::path::{Path, PathBuf};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    /// Held by each test that draws on Windows' software device (WARP): with several at once its
    /// compiler sometimes ends the process in an access violation (in `d3d10warp!FeCleanup` and
    /// `PixelJitProgram`, about 1 run in 130 of `cargo test`; none in 669 with one at a time).
    pub(crate) fn one_software_device() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        // (A test that failed while it held it is no reason for the others to fail.)
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) unsafe fn run(
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        f: impl FnOnce(&ID3D12GraphicsCommandList),
    ) {
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .unwrap();
        f(&list);
        list.Close().unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().unwrap())]);
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        assert_eq!(
            WaitForSingleObject(event, 20_000),
            WAIT_OBJECT_0,
            "the card did not finish"
        );
        let _ = CloseHandle(event);
    }

    pub(crate) fn tex_desc(
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        flags: D3D12_RESOURCE_FLAGS,
    ) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: flags,
        }
    }

    pub(crate) unsafe fn committed(
        device: &ID3D12Device,
        kind: D3D12_HEAP_TYPE,
        desc: &D3D12_RESOURCE_DESC,
        state: D3D12_RESOURCE_STATES,
    ) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: kind,
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut res)
            .unwrap();
        res.unwrap()
    }

    fn buffer_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Alignment: 0,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        }
    }

    unsafe fn location(
        res: &ID3D12Resource,
        fp: Option<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
    ) -> D3D12_TEXTURE_COPY_LOCATION {
        match fp {
            Some(fp) => D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(std::mem::transmute_copy(res)),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: fp,
                },
            },
            None => D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(std::mem::transmute_copy(res)),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            },
        }
    }

    /// A texture holding `data` (rows of `width` pixels of 4 bytes), readable by a pixel shader.
    pub(crate) unsafe fn upload(
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        data: &[u8],
    ) -> ID3D12Resource {
        assert_eq!(data.len(), width as usize * height as usize * 4);
        let desc = tex_desc(width, height, format, D3D12_RESOURCE_FLAG_NONE);
        let tex = committed(
            device,
            D3D12_HEAP_TYPE_DEFAULT,
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut fp), None, None, Some(&mut total));
        let staging = committed(
            device,
            D3D12_HEAP_TYPE_UPLOAD,
            &buffer_desc(total),
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let mut at: *mut c_void = std::ptr::null_mut();
        staging.Map(0, None, Some(&mut at)).unwrap();
        for y in 0..height as usize {
            let row = &data[y * width as usize * 4..(y + 1) * width as usize * 4];
            std::ptr::copy_nonoverlapping(
                row.as_ptr(),
                (at as *mut u8).add(fp.Offset as usize + y * fp.Footprint.RowPitch as usize),
                row.len(),
            );
        }
        staging.Unmap(0, None);
        run(device, queue, |list| {
            list.CopyTextureRegion(
                &location(&tex, None),
                0,
                0,
                0,
                &location(&staging, Some(fp)),
                None,
            );
            list.ResourceBarrier(&[crate::capture::transition(
                &tex,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            )]);
        });
        tex
    }

    /// The pixels of a texture in `state` (rows of 4 bytes a pixel).
    pub(crate) unsafe fn download(
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        tex: &ID3D12Resource,
        state: D3D12_RESOURCE_STATES,
    ) -> Vec<u8> {
        let desc = tex.GetDesc();
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut fp), None, None, Some(&mut total));
        let staging = committed(
            device,
            D3D12_HEAP_TYPE_READBACK,
            &buffer_desc(total),
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        run(device, queue, |list| {
            list.ResourceBarrier(&[crate::capture::transition(
                tex,
                state,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            list.CopyTextureRegion(
                &location(&staging, Some(fp)),
                0,
                0,
                0,
                &location(tex, None),
                None,
            );
            list.ResourceBarrier(&[crate::capture::transition(
                tex,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                state,
            )]);
        });
        let mut at: *mut c_void = std::ptr::null_mut();
        staging.Map(0, None, Some(&mut at)).unwrap();
        let width = desc.Width as usize * 4;
        let mut out = Vec::with_capacity(width * desc.Height as usize);
        for y in 0..desc.Height as usize {
            out.extend_from_slice(std::slice::from_raw_parts(
                (at as *const u8).add(fp.Offset as usize + y * fp.Footprint.RowPitch as usize),
                width,
            ));
        }
        staging.Unmap(0, None);
        out
    }

    /// A 24-bit BMP of RGBA rows.
    fn write_bmp(path: &Path, width: u32, height: u32, rgba: &[u8]) {
        let row = (width as usize * 3).div_ceil(4) * 4;
        let mut out = Vec::with_capacity(54 + row * height as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&((54 + row * height as usize) as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(width as i32).to_le_bytes());
        out.extend_from_slice(&(-(height as i32)).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0; 24]);
        for y in 0..height as usize {
            let mut n = 0;
            for x in 0..width as usize {
                let p = &rgba[(y * width as usize + x) * 4..];
                out.extend_from_slice(&[p[2], p[1], p[0]]);
                n += 3;
            }
            out.resize(out.len() + row - n, 0);
        }
        std::fs::write(path, out).unwrap();
    }

    /// A made-up scene: a far wall with a grid, a box 2 m away, a thin pole 1 m away and a box
    /// 0.4 m away at the bottom. Returns the picture (RGBA), the depth (near / z) and their sizes.
    fn scene(near: f32) -> (Vec<u8>, (u32, u32), Vec<f32>, (u32, u32), (u32, u32)) {
        let (w, h) = (1920u32, 1080u32);
        let (dw, dh, used_h) = (960u32, 544u32, 540u32);
        let mut color = vec![0u8; (w * h * 4) as usize];
        let mut depth = vec![0f32; (dw * dh) as usize];
        // What is at a point of the picture (u, v in 0..1): colour and distance in metres.
        let at = |u: f32, v: f32| -> ([u8; 3], f32) {
            if (0.47..0.4762).contains(&u) && v > 0.1 {
                return ([250, 240, 60], 1.0); // the pole
            }
            if (0.55..0.85).contains(&u) && v > 0.72 {
                let stripe = ((u * 60.0) as i32 + (v * 34.0) as i32) % 2 == 0;
                return (if stripe { [230, 70, 60] } else { [120, 30, 30] }, 0.4);
            }
            if (0.2..0.4).contains(&u) && (0.3..0.7).contains(&v) {
                let stripe = ((u * 80.0) as i32) % 2 == 0;
                return (
                    if stripe {
                        [60, 110, 230]
                    } else {
                        [30, 50, 120]
                    },
                    2.0,
                );
            }
            let line = ((u * 1920.0) as i32 % 64 < 2) || ((v * 1080.0) as i32 % 64 < 2);
            let shade = (60.0 + 120.0 * u) as u8;
            (
                if line {
                    [245, 245, 245]
                } else {
                    [shade, (200.0 - 100.0 * v) as u8, 90]
                },
                20.0,
            )
        };
        for y in 0..h {
            for x in 0..w {
                let (c, _) = at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                let i = ((y * w + x) * 4) as usize;
                color[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        for y in 0..used_h {
            for x in 0..dw {
                let (_, z) = at(
                    (x as f32 + 0.5) / dw as f32,
                    (y as f32 + 0.5) / used_h as f32,
                );
                depth[(y * dw + x) as usize] = near / z;
            }
        }
        (color, (w, h), depth, (dw, dh), (dw, used_h))
    }

    fn info_value(text: &str, key: &str) -> Option<f32> {
        text.lines().find_map(|l| {
            l.split_once('=')
                .filter(|(k, _)| k.trim() == key)
                .and_then(|(_, v)| v.trim().parse().ok())
        })
    }

    /// (0.5.140) A fade of the game's to black is over the whole of both eyes' pictures and no longer
    /// on the panel, where what is written stays; with something to be seen through, nothing is.
    #[test]
    fn a_fade_is_over_the_whole_view() {
        const W: u32 = 192;
        const H: u32 = 108;
        let _turn = one_software_device();
        // SAFETY: Direct3D 12 calls on objects made here.
        unsafe {
            LoadLibraryW(w!("d3d12.dll")).unwrap();
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
                windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
                factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(
                &adapter,
                windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0,
                &mut device,
            )
            .unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let mut renderer = Renderer::new(&device).unwrap();
            let target = || {
                committed(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &tex_desc(W, H, rgba, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )
            };
            let (left, right, panel) = (target(), target(), target());
            renderer
                .set_eye_targets([&[left.as_raw()], &[right.as_raw()]], rgba, W, H)
                .unwrap();
            renderer
                .set_ui_targets(&[panel.as_raw()], rgba, W, H, 0)
                .unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let n = (W * H) as usize;
            let picture = upload(&device, &queue, W, H, rgba, &[200, 160, 80, 255].repeat(n));
            let black = upload(&device, &queue, W, H, rgba, &[0, 0, 0, 255].repeat(n));
            let mut value = 0;
            // The game's interface: `black` over all of it, a word, bars if any, a clear corner.
            let mut draw = |fade: u8, bars: bool, clear: bool, fades: bool, dark: bool| {
                let mut data = [0, 0, 0, fade].repeat(n);
                for (i, p) in data.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i as u32 % W, i as u32 / W);
                    if (90..100).contains(&x) && (80..84).contains(&y) {
                        p.copy_from_slice(&[230; 4]);
                    } else if bars && !(6..H - 6).contains(&y) {
                        p[3] = 255;
                    } else if clear && x < W / 3 && y < H / 2 {
                        p[3] = 0;
                    }
                }
                let ui = upload(&device, &queue, W, H, rgba, &data);
                let frame_of = |tex: &ID3D12Resource, eye, serial, ui| Frame {
                    tex: tex.clone(),
                    slot: 0,
                    fence_value: 0,
                    serial,
                    width: W,
                    height: H,
                    format: rgba,
                    head_driven: true,
                    pose_seq: 0,
                    ui,
                    fov_deg: 99.0,
                    depth: None,
                    eye,
                    stamp: 0,
                    cam: None,
                    aspect: 1.411,
                    shift: [0.0; 2],
                };
                let ui = crate::capture::Ui {
                    tex: ui,
                    width: W,
                    height: H,
                    format: rgba,
                    shape: crate::math::UI_SHAPE,
                };
                // `dark`: the newest picture is black, and the other eye still has its last one.
                let frame = frame_of(
                    if dark { &black } else { &picture },
                    u8::from(dark),
                    2,
                    Some(ui),
                );
                let last = frame_of(&picture, 2, 1, None);
                let look = UiLook {
                    alpha: 0,
                    brightness: 1.0,
                    hide_center: 0.0,
                    no_bars: bars,
                    fades,
                    markers: false,
                    wrist: false,
                    off: 0,
                    steady: false,
                    view: None,
                };
                let stereo = Stereo {
                    k: 0.0,
                    max_shift: 0.0,
                    steps: 1,
                    inverted: true,
                    show_depth: false,
                    bars: 0.0,
                    fill: 0.0,
                    fill_margin_px: 0.0,
                    fill_blur_px: 0.0,
                    alternate: dark,
                    pure: dark,
                    aim: 0.0,
                    afw_baseline: 0.0,
                    blurred: false,
                };
                value += 1;
                assert!(renderer.ready());
                renderer
                    .draw_stereo(
                        [0, 0],
                        &frame,
                        Some(&last).filter(|_| dark),
                        &stereo,
                        Some((0, look)),
                        &fence,
                        value,
                    )
                    .unwrap();
                assert!(renderer.wait_idle(20_000));
                let at = |t: &ID3D12Resource, x: u32, y: u32| {
                    let p = download(&device, &queue, t, D3D12_RESOURCE_STATE_RENDER_TARGET);
                    let i = ((y * W + x) * 4) as usize;
                    [p[i], p[i + 1], p[i + 2], p[i + 3]]
                };
                // The eyes' corners, then the panel: where there is nothing, and the word.
                [
                    at(&left, 1, 1),
                    at(&right, W - 2, H - 2),
                    at(&panel, 150, 50),
                    at(&panel, 95, 82),
                ]
            };
            let close = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 5);
            let seen = [200, 160, 80, 255];
            for bars in [false, true] {
                let none = draw(0, bars, false, true, false);
                assert!(close(none[0], seen) && close(none[1], seen), "{none:?}");
                assert!(
                    close(none[2], [0; 4]) && close(none[3], [230; 4]),
                    "{none:?}"
                );
                let half = draw(128, bars, false, true, false);
                for eye in &half[..2] {
                    assert!(close(*eye, [100, 80, 40, 255]), "{half:?}");
                }
                assert!(
                    close(half[2], [0; 4]) && close(half[3], [230; 4]),
                    "{half:?}"
                );
                let all = draw(255, bars, false, true, false);
                for eye in &all[..2] {
                    assert!(close(*eye, [0, 0, 0, 255]), "{all:?}");
                }
                assert!(close(all[2], [0; 4]) && close(all[3], [230; 4]), "{all:?}");
            }
            // Black, but not everywhere: as it is, on the panel.
            let some = draw(255, false, true, true, false);
            assert!(
                close(some[0], seen) && close(some[2], [0, 0, 0, 255]),
                "{some:?}"
            );
            // And with a menu or the wheel open.
            let menu = draw(255, false, false, false, false);
            assert!(
                close(menu[0], seen) && close(menu[2], [0, 0, 0, 255]),
                "{menu:?}"
            );
            // The game's own picture gone black: for both eyes at once.
            let gone = draw(0, false, false, true, true);
            for eye in &gone[..2] {
                assert!(close(*eye, [0, 0, 0, 255]), "{gone:?}");
            }
        }
    }

    /// (0.5.166) The look (`contrast`, `colour`, `shadows`): at 0 the game's picture as it is; else
    /// black and white stay, the greys go only up, and a grey has no colour put on it.
    #[test]
    fn the_look_keeps_black_and_white() {
        const W: u32 = 256;
        const H: u32 = 8;
        let _turn = one_software_device();
        // SAFETY: Direct3D 12 calls on objects made here.
        unsafe {
            LoadLibraryW(w!("d3d12.dll")).unwrap();
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
                windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
                factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(
                &adapter,
                windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0,
                &mut device,
            )
            .unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let mut renderer = Renderer::new(&device).unwrap();
            let target = || {
                committed(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &tex_desc(W, H, rgba, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )
            };
            let (left, right) = (target(), target());
            renderer
                .set_eye_targets([&[left.as_raw()], &[right.as_raw()]], rgba, W, H)
                .unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            // Every grey across; the lower half a dull brown.
            let mut data = Vec::new();
            for y in 0..H {
                for x in 0..=u8::MAX {
                    data.extend(if y < H / 2 {
                        [x, x, x, 255]
                    } else {
                        [130, 110, 90, 255]
                    });
                }
            }
            let frame = Frame {
                tex: upload(&device, &queue, W, H, rgba, &data),
                slot: 0,
                fence_value: 0,
                serial: 1,
                width: W,
                height: H,
                format: rgba,
                head_driven: true,
                pose_seq: 0,
                ui: None,
                fov_deg: 99.0,
                depth: None,
                eye: 0,
                stamp: 0,
                cam: None,
                aspect: 1.411,
                shift: [0.0; 2],
            };
            let stereo = Stereo {
                k: 0.0,
                max_shift: 0.0,
                steps: 1,
                inverted: true,
                show_depth: false,
                bars: 0.0,
                fill: 0.0,
                fill_margin_px: 0.0,
                fill_blur_px: 0.0,
                alternate: false,
                pure: false,
                aim: 0.0,
                afw_baseline: 0.0,
                blurred: false,
            };
            let mut value = 0;
            // The greys (red, green and blue apart) and the brown, in both eyes alike.
            let mut draw = |contrast: f32, colour: f32, shadows: f32| {
                crate::config::update(|c| {
                    (c.contrast, c.colour, c.shadows, c.sharpen) = (contrast, colour, shadows, 0.0)
                });
                value += 1;
                assert!(renderer.ready());
                renderer
                    .draw_stereo([0, 0], &frame, None, &stereo, None, &fence, value)
                    .unwrap();
                assert!(renderer.wait_idle(20_000));
                let of = |t| download(&device, &queue, t, D3D12_RESOURCE_STATE_RENDER_TARGET);
                let p = of(&left);
                assert!(p == of(&right));
                let at = |x: u32, y: u32| {
                    let i = ((y * W + x) * 4) as usize;
                    [p[i], p[i + 1], p[i + 2]].map(i32::from)
                };
                let greys: Vec<[i32; 3]> = (0..W).map(|x| at(x, 2)).collect();
                (greys, at(128, H - 2))
            };
            let same = draw(0.0, 0.0, 0.0);
            assert!(same.0.iter().enumerate().all(|(x, g)| *g == [x as i32; 3]));
            assert_eq!(same.1, [130, 110, 90]);
            for (contrast, colour, shadows) in [
                (0.35, 0.2, 0.0),
                (1.0, 1.0, -0.5),
                (-0.5, -1.0, 1.0),
                (1.0, 0.0, 1.0),
            ] {
                let (greys, _) = draw(contrast, colour, shadows);
                assert!(greys[0][0] <= 1 && greys[255][0] >= 254, "{greys:?}");
                for g in greys.windows(2) {
                    assert!(g[1][0] >= g[0][0] - 1, "{greys:?}");
                    assert!(g[0].iter().all(|v| v.abs_diff(g[0][0]) <= 1), "{greys:?}");
                }
            }
            let (greys, brown) = draw(0.5, 0.0, 0.0);
            assert!(greys[50][0] < 45 && greys[210][0] > 212, "{greys:?}");
            assert!(brown[0] - brown[2] > 40, "{brown:?}");
            let (_, vivid) = draw(0.0, 0.5, 0.0);
            assert!(vivid[0] - vivid[2] > 50, "{vivid:?}");
            let (_, grey) = draw(0.0, -1.0, 0.0);
            assert!(grey[0].abs_diff(grey[2]) <= 1, "{grey:?}");
            let (lifted, _) = draw(0.0, 0.0, 0.5);
            assert!(lifted[40][0] > 50 && lifted[240][0] < 243, "{lifted:?}");
            crate::config::update(|c| {
                let d = crate::config::Config::DEFAULT;
                (c.contrast, c.colour, c.shadows, c.sharpen) =
                    (d.contrast, d.colour, d.shadows, d.sharpen)
            });
        }
    }

    /// The game's interface with its markers in parts (`math::markers_at`), on the software card:
    /// what is written about a marker is taken out of the rows shown over the world and goes to a
    /// part of its own; with nothing written the rows are whole. `VR_UI`: a folder with pictures of
    /// the interface (`*.rgba`, 1920 x 1080) to draw too, into `*.parts`.
    #[test]
    fn the_markers_are_drawn_in_parts() {
        const W: usize = 1920;
        const H: usize = 1080;
        let card = crate::math::card_part(crate::math::UI_SHAPE);
        let icon = |x: usize, y: usize| (300..340).contains(&x) && (500..540).contains(&y);
        // A second icon where the writing goes when there is any.
        let hid = |x: usize, y: usize| (1200..1240).contains(&x) && (500..580).contains(&y);
        let boxed = |x: usize, y: usize| (1030..1566).contains(&x) && (400..680).contains(&y);
        let made = |written: bool| -> Vec<u8> {
            (0..W * H)
                .flat_map(|i| {
                    let (x, y) = (i % W, i / W);
                    if written && boxed(x, y) {
                        [32, 32, 44, 255]
                    } else if icon(x, y) || hid(x, y) {
                        [200, 100, 50, 255]
                    } else {
                        [0; 4]
                    }
                })
                .collect()
        };
        let _turn = one_software_device();
        // SAFETY: Direct3D 12 calls on objects made here.
        unsafe {
            LoadLibraryW(w!("d3d12.dll")).unwrap();
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
                windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
                factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(
                &adapter,
                windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0,
                &mut device,
            )
            .unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let mut renderer = Renderer::new(&device).unwrap();
            let target = |w: u32, h: u32| {
                committed(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &tex_desc(w, h, rgba, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET),
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )
            };
            let room = crate::math::markers_room(H as u32);
            let (both, panel) = (target(64, 36), target(W as u32, H as u32 + room));
            renderer
                .set_targets(&[both.as_raw()], rgba, 64, 36)
                .unwrap();
            renderer
                .set_ui_targets(&[panel.as_raw()], rgba, W as u32, H as u32, room)
                .unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let mut value = 0;
            let mut view = None;
            let no_bars = std::cell::Cell::new(false);
            let off = std::cell::Cell::new(0);
            let of_eye = std::cell::Cell::new(0);
            let mut draw = |data: &[u8], markers: bool, view| -> Vec<u8> {
                let tex = upload(&device, &queue, W as u32, H as u32, rgba, data);
                let frame = Frame {
                    tex: tex.clone(),
                    slot: 0,
                    fence_value: 0,
                    serial: 1,
                    width: W as u32,
                    height: H as u32,
                    format: rgba,
                    head_driven: true,
                    pose_seq: 0,
                    ui: Some(crate::capture::Ui {
                        tex,
                        width: W as u32,
                        height: H as u32,
                        format: rgba,
                        shape: crate::math::UI_SHAPE,
                    }),
                    fov_deg: 99.0,
                    depth: None,
                    eye: of_eye.get(),
                    stamp: 0,
                    cam: None,
                    aspect: 1.411,
                    shift: [0.0; 2],
                };
                let look = UiLook {
                    alpha: 0,
                    brightness: 1.0,
                    hide_center: 0.0,
                    no_bars: no_bars.get(),
                    fades: false,
                    markers,
                    wrist: off.get() != 0,
                    off: off.get(),
                    steady: of_eye.get() != 0,
                    view,
                };
                value += 1;
                assert!(renderer.ready());
                renderer
                    .draw(0, &frame, Some((0, look)), &fence, value)
                    .unwrap();
                assert!(renderer.wait_idle(20_000));
                download(&device, &queue, &panel, D3D12_RESOURCE_STATE_RENDER_TARGET)
            };
            let [all, alone, over_radar] =
                crate::math::markers_at(W as u32, H as u32, crate::math::UI_SHAPE);
            let top = crate::math::markers_rows(crate::math::UI_SHAPE)[0] * H as f32;
            // A pixel of the interface, in the rows over the world and in the part alone.
            let over = |p: &[u8], x: usize, y: usize| {
                let i = ((all[1] as usize + y - top.round() as usize) * W + x) * 4;
                [p[i], p[i + 1], p[i + 2], p[i + 3]]
            };
            let by = |p: &[u8], x: usize, y: usize| {
                let (cx, cy) = (card[0] * W as f32, card[1] * H as f32);
                let y = alone[1] as usize + y - cy.round() as usize;
                let i = (y * W + x - cx.round() as usize) * 4;
                [p[i], p[i + 1], p[i + 2], p[i + 3]]
            };
            let orange = [200, 100, 50, 255];
            let with = draw(&made(true), true, view);
            assert_eq!(over(&with, 320, 520), orange);
            assert_eq!(over(&with, 1220, 520), [0; 4]);
            assert_eq!(over(&with, 1300, 600), [0; 4]);
            assert_eq!(by(&with, 1300, 600), [32, 32, 44, 255]);
            assert_eq!(by(&with, 1300, 700), [0; 4]);
            assert_eq!(with[..W * H * 4], made(true)[..]);
            let without = draw(&made(false), true, view);
            assert_eq!(over(&without, 320, 520), orange);
            assert_eq!(over(&without, 1220, 520), orange);
            assert_eq!(by(&without, 1220, 520), [0; 4]);
            // Closed: the interface alone, nothing left below.
            let closed = draw(&made(true), false, view);
            assert_eq!(closed[..W * H * 4], made(true)[..]);
            assert!(closed[W * H * 4..].iter().all(|b| *b == 0));

            // (0.5.95) With the camera known, the icon the writing covers is shown where it was
            // seen before, also with the head turned; not once the player has gone far, and
            // nothing is left of it when it goes away with nothing written.
            let tan = (1.652f32, 1.171f32);
            let camera = |yaw: f32, x: f32| {
                let (s, c) = yaw.to_radians().sin_cos();
                let cam = crate::cam::Cam {
                    eye: 0,
                    fov_deg: 99.0,
                    near: 0.05,
                    far: 1000.0,
                    pose_seq: 0,
                    m: [
                        c, -s, 0.0, 0.0, s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, 6.0, 7.0, 1.0,
                    ],
                    aspect: 1.411,
                    shift: [0.0; 2],
                };
                Some((cam, tan))
            };
            let close = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 6);
            view = camera(0.0, 0.0);
            draw(&made(false), true, view);
            let kept = draw(&made(true), true, view);
            assert!(close(over(&kept, 1220, 520), orange));
            // (0.5.97) Whole, also when it was only seen there.
            assert!(close(over(&kept, 1220, 570), orange));
            assert_eq!(over(&kept, 1300, 600), [0; 4]);
            assert_eq!(by(&kept, 1300, 600), [32, 32, 44, 255]);
            // Turned 5 degrees to the right (yaw clockwise from north): it is that much further left.
            let kept = draw(&made(true), true, camera(5.0, 0.5));
            let t = (1220.0 / 960.0 - 1.0) * tan.0;
            let x = ((t.atan() - 5f32.to_radians()).tan() / tan.0 + 1.0) * 960.0;
            assert!(x > 1040.0 && close(over(&kept, x as usize, 520), orange));
            assert_eq!(over(&kept, 1220, 520), [0; 4]);
            let far = draw(&made(true), true, camera(0.0, 20.0));
            assert_eq!(over(&far, 1220, 520), [0; 4]);
            draw(&made(false), true, view);
            draw(&vec![0; W * H * 4], true, view);
            let gone = draw(&made(true), true, view);
            assert_eq!(over(&gone, 1220, 520), [0; 4]);
            // What can be done with it, written a moment before its box: not remembered, at any
            // height it goes down through.
            for top in (556..700).step_by(9) {
                let mut p = vec![0; W * H * 4];
                for y in top..top + 27 {
                    for x in (1053..1083).chain(1092..1240) {
                        p[(y * W + x) * 4..][..4].copy_from_slice(&[120; 4]);
                    }
                }
                draw(&p, true, view);
                let after = draw(&made(true), true, view);
                assert_eq!(over(&after, 1200, top + 12), [0; 4], "{top}");
            }

            // An icon at the radar's top edge: whole on the panel. Without the radar, in the world.
            let radar = |there: bool| {
                let mut p = made(false);
                for y in 795..990 {
                    for x in (32..450).filter(|_| there || y < 830) {
                        let edge = (200..240).contains(&x) && y < 830;
                        if there || edge {
                            let c = if edge {
                                [200, 100, 50, 255]
                            } else {
                                [90, 110, 90, 255]
                            };
                            p[(y * W + x) * 4..][..4].copy_from_slice(&c);
                        }
                    }
                }
                p
            };
            let part = |p: &[u8], x: usize, y: usize| {
                let from = (0.75 - crate::math::RADAR_OVER) * H as f32;
                let y = over_radar[1] as usize + y - from.round() as usize;
                let i = (y * W + over_radar[0] as usize + x) * 4;
                [p[i], p[i + 1], p[i + 2], p[i + 3]]
            };
            let there = draw(&radar(true), true, view);
            assert_eq!(over(&there, 220, 800), [0; 4]);
            assert_eq!(part(&there, 220, 800), orange);
            assert_eq!(part(&there, 100, 780), [0; 4]);
            let not = draw(&radar(false), true, view);
            assert_eq!(over(&not, 220, 800), orange);
            assert_eq!(part(&not, 220, 800), [0; 4]);

            // (0.5.106) The cinema bars of a cutscene, 54 rows each; words on the lower one and over
            // the picture; `everywhere`: what the game covers all of it with.
            let scene = |everywhere: u8| {
                let mut p = [0, 0, 0, everywhere].repeat(W * H);
                for y in (0..54).chain(H - 54..H) {
                    for x in 0..W {
                        p[(y * W + x) * 4 + 3] = 255;
                    }
                }
                for (y0, y1) in [(900, 930), (1040, 1060)] {
                    for y in y0..y1 {
                        for x in 800..1100 {
                            let c = if x < 820 { [0, 0, 0, 255] } else { [230; 4] };
                            p[(y * W + x) * 4..][..4].copy_from_slice(&c);
                        }
                    }
                }
                p
            };
            let at = |p: &[u8], x: usize, y: usize| {
                let i = (y * W + x) * 4;
                [p[i], p[i + 1], p[i + 2], p[i + 3]]
            };
            assert_eq!(draw(&scene(0), false, None)[..W * H * 4], scene(0)[..]);
            no_bars.set(true);
            let clear = draw(&scene(0), false, None);
            for y in [2, 30, 52, H - 52, H - 3] {
                assert_eq!(at(&clear, 300, y), [0; 4], "row {y}");
            }
            assert!(close(at(&clear, 900, 1050), [230; 4]));
            assert!(close(at(&clear, 900, 915), [230; 4]));
            assert_eq!(at(&clear, 810, 915), [0, 0, 0, 255]);
            // Half way to black, the bars go with the rest; all black (or a menu) is left as it is.
            let half = draw(&scene(128), false, None);
            assert!(close(at(&half, 300, 30), [0, 0, 0, 128]));
            assert!(close(at(&half, 300, 540), [0, 0, 0, 128]));
            assert_eq!(draw(&scene(255), false, None)[..W * H * 4], scene(255)[..]);
            // Without bars nothing changes.
            assert_eq!(draw(&made(true), false, None)[..W * H * 4], made(true)[..]);
            no_bars.set(false);

            // (0.5.180) A prompt on a thing in the world, which each eye sees in another place, and the radar: the
            // prompt stays where the first eye has it, the radar is the newest.
            let eyes = |at: usize, turned: u8| -> Vec<u8> {
                (0..W * H)
                    .flat_map(|i| match (i % W, i / W) {
                        (x, y) if (at..at + 120).contains(&x) && (500..530).contains(&y) => {
                            [240; 4]
                        }
                        (40..440, 830..1040) => [turned, 90, 60, 255],
                        _ => [0; 4],
                    })
                    .collect()
            };
            let shown = |p: &[u8]| {
                let at = (0..W).find(|x| p[(515 * W + x) * 4] == 240);
                (at, p[(900 * W + 200) * 4])
            };
            for (eye, at, turned, wait, want) in [
                (2, 900, 10, 0, (Some(900), 10)),
                (1, 860, 20, 0, (Some(860), 20)),
                (2, 900, 30, 0, (Some(860), 30)),
                (1, 864, 40, 0, (Some(864), 40)),
                (2, 904, 50, 0, (Some(864), 50)),
                // The first eye's is too old; then pictures of no eye, whose prompt is theirs.
                (2, 908, 60, 3100, (Some(908), 60)),
                (0, 880, 70, 0, (Some(880), 70)),
                (2, 912, 80, 0, (Some(912), 80)),
            ] {
                of_eye.set(eye);
                std::thread::sleep(std::time::Duration::from_millis(wait));
                let p = draw(&eyes(at, turned), false, None);
                assert_eq!(shown(&p), want, "eye {eye} at {at}");
            }
            of_eye.set(0);

            // (0.5.176) Without what is on the wrist: a picture with round icons (36 or 25 wide), bars and boxes
            // where the game has them, each with its colour.
            const HEART: [u8; 4] = [240, 170, 190, 255];
            const ENERGY: [u8; 4] = [110, 230, 210, 255];
            const MONEY: [u8; 4] = [60, 50, 90, 255];
            const GUN: [u8; 4] = [90, 90, 120, 255];
            const MAP: [u8; 4] = [90, 110, 90, 255];
            const NAME: [u8; 4] = [30, 30, 50, 255];
            let hud = |health: bool, money: usize, map: bool, name: bool| {
                let mut p = vec![0u8; W * H * 4];
                let mut put =
                    |x0: usize, y0: usize, w: usize, h: usize, round: bool, c: [u8; 4]| {
                        for (y, x) in (y0..y0 + h).flat_map(|y| (x0..x0 + w).map(move |x| (y, x))) {
                            let r = w as f32 * 0.5;
                            let far = (x as f32 + 0.5 - x0 as f32 - r)
                                .hypot(y as f32 + 0.5 - y0 as f32 - h as f32 * 0.5);
                            if !round || far < r {
                                p[(y * W + x) * 4..][..4].copy_from_slice(&c);
                            }
                        }
                    };
                let first = if health { 53 } else { 32 };
                for (there, y, c) in [(health, 23, HEART), (true, first, ENERGY)] {
                    if there {
                        put(32, y, 26, 26, true, c);
                        put(62, y + 5, 140, 15, false, c);
                    }
                }
                if money > 100 {
                    // The rounds and the gun, and lower with the stars over them.
                    put(1833, 30, 50, 24, false, GUN);
                    put(1711, money - 52, 177, 44, false, GUN);
                }
                for y in [money, money + 37] {
                    put(1853, y, 36, 36, true, MONEY);
                    put(1753, y + 5, 90, 25, false, MONEY);
                }
                if map {
                    put(32, 820, 416, 231, false, MAP);
                    put(460, 900, 15, 15, false, MAP);
                }
                if name {
                    put(32, 772, 302, 36, false, NAME);
                }
                p
            };
            let has =
                |p: &[u8], c: [u8; 4]| p[..W * H * 4].chunks_exact(4).filter(|v| *v == c).count();
            for (health, money, map, name) in [
                (true, 122, true, true),
                (false, 197, true, false),
                (true, 27, false, false),
                (false, 102, true, false),
            ] {
                let p = hud(health, money, map, name);
                off.set(7);
                let d = draw(&p, false, None);
                let what = format!("{health} {money} {map} {name}");
                assert_eq!(has(&d, HEART), 0, "{what}");
                assert_eq!(has(&d, GUN), 0, "{what}");
                assert_eq!(has(&d, MAP), 0, "{what}");
                for c in [ENERGY, MONEY, NAME] {
                    assert_eq!(has(&d, c), has(&p, c), "{what} {c:?}");
                }
                // On the wrist: the radar whole, the gun whole, and no money.
                let below = d[W * H * 4..].chunks_exact(4);
                let count = |c: [u8; 4]| below.clone().filter(|v| *v == c).count();
                assert!(count(MAP).abs_diff(has(&p, MAP)) < 20, "{what}");
                assert!(count(GUN).abs_diff(has(&p, GUN)) < 20, "{what}");
                assert_eq!(count(MONEY), 0, "{what}");
                // Each alone.
                off.set(crate::math::OFF_HEALTH);
                let d = draw(&p, false, None);
                assert_eq!((has(&d, HEART), has(&d, GUN)), (0, has(&p, GUN)), "{what}");
                assert_eq!(has(&d, MAP), has(&p, MAP), "{what}");
                off.set(0);
                assert_eq!(draw(&p, false, None)[..W * H * 4], p[..], "{what}");
            }
            // The widest words go over the radar's edge: whole. And a menu over the bars is no health.
            let mut p = hud(true, 27, true, false);
            for (y, x) in (870..1000).flat_map(|y| (449..1475).map(move |x| (y, x))) {
                p[(y * W + x) * 4..][..4].copy_from_slice(&[250; 4]);
            }
            for (y, x) in (10..120).flat_map(|y| (10..400).map(move |x| (y, x))) {
                p[(y * W + x) * 4..][..4].copy_from_slice(&NAME);
            }
            off.set(7);
            let d = draw(&p, false, None);
            assert_eq!(has(&d, [250; 4]), has(&p, [250; 4]));
            assert_eq!(has(&d, NAME), has(&p, NAME));
            assert_eq!(has(&d, MAP), 0);
            off.set(0);

            for e in std::env::var("VR_UI")
                .into_iter()
                .flat_map(|d| std::fs::read_dir(d).unwrap())
            {
                let path = e.unwrap().path();
                if path.extension().is_some_and(|x| x == "rgba") {
                    let data = std::fs::read(&path).unwrap();
                    // (`VR_OFF`: closed, without what is on the wrist.)
                    let apart = std::env::var("VR_OFF").ok().and_then(|v| v.parse().ok());
                    off.set(apart.unwrap_or(0));
                    let p = draw(&data, apart.is_none(), None);
                    std::fs::write(path.with_extension("parts"), p).unwrap();
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn stereo_offline() {
        let out = PathBuf::from(std::env::var("VR_OUT").unwrap_or_else(|_| ".".into()));
        std::fs::create_dir_all(&out).unwrap();
        let near: f32 = std::env::var("VR_NEAR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.12);
        let strength: f32 = std::env::var("VR_STRENGTH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let steps: u32 = std::env::var("VR_STEPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(48);
        let max_shift: f32 = std::env::var("VR_MAX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.03);
        let eye_width: u32 = std::env::var("VR_WIDTH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1920);
        let mut fov_deg = 104.0f32;
        let mut shape = 0.0f32;
        let fill: f32 = std::env::var("VR_FILL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let fill_margin_px: f32 = std::env::var("VR_MARGIN_PX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        let fill_blur_px: f32 = std::env::var("VR_BLUR_PX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        let bars: Option<f32> = std::env::var("VR_BARS").ok().and_then(|v| v.parse().ok());

        // The game's picture and depth: a dump when there is one, else the made-up scene.
        let dump = std::env::var("VR_DUMP")
            .ok()
            .map(PathBuf::from)
            .filter(|d| d.join("estereo_info.txt").is_file());
        let (color, (w, h), format, depth, (dw, dh), used) = match &dump {
            Some(dir) => {
                let info = std::fs::read_to_string(dir.join("estereo_info.txt")).unwrap();
                let get = |k: &str| info_value(&info, k).unwrap() as u32;
                let name = |k: &str| {
                    info.lines()
                        .find_map(|l| {
                            l.split_once('=')
                                .filter(|(a, _)| a.trim() == k)
                                .map(|(_, v)| v.trim().to_string())
                        })
                        .unwrap()
                };
                let (w, h, dw, dh) = (
                    get("color_width"),
                    get("color_height"),
                    get("depth_width"),
                    get("depth_height"),
                );
                let color = std::fs::read(dir.join(name("color"))).unwrap();
                let bytes = std::fs::read(dir.join(name("depth"))).unwrap();
                let depth: Vec<f32> = bytes
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                if let Some(f) = info_value(&info, "fov_deg").filter(|f| *f >= 30.0) {
                    fov_deg = f;
                }
                shape = info_value(&info, "aspect").unwrap_or(0.0);
                (
                    color,
                    (w, h),
                    DXGI_FORMAT(get("color_format") as i32),
                    depth,
                    (dw, dh),
                    (get("depth_used_width"), get("depth_used_height")),
                )
            }
            None => {
                let (color, size, depth, dsize, used) = scene(near);
                (color, size, DXGI_FORMAT_R8G8B8A8_UNORM, depth, dsize, used)
            }
        };
        let (eye_w, eye_h) = (
            eye_width,
            (u64::from(h) * u64::from(eye_width) / u64::from(w)) as u32,
        );
        let aspect = crate::capture::view_aspect(shape, w, h);
        let (th, _) = crate::math::fov_tangents(fov_deg, aspect, false, 1.0);
        let stereo = Stereo {
            k: crate::math::stereo_shift(0.064 * strength, near, th),
            max_shift,
            steps,
            inverted: true,
            show_depth: false,
            // The made-up scene has no bars; the game's picture has the ones the host takes.
            fill,
            fill_margin_px,
            fill_blur_px,
            bars: bars.unwrap_or(if dump.is_some() { 49.0 / 3840.0 } else { 0.0 }),
            alternate: false,
            pure: false,
            aim: 0.0,
            afw_baseline: 0.0,
            blurred: false,
        };
        // Alternate eyes: VR_EYE (1 left, 2 right) the eye the dump was drawn for, and
        // VR_DUMP_OTHER a dump of the picture before it (drawn for the other eye).
        let eye_of_dump: u8 = std::env::var("VR_EYE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let other_dump = std::env::var("VR_DUMP_OTHER")
            .ok()
            .map(PathBuf::from)
            .filter(|d| d.join("estereo_info.txt").is_file());
        println!("picture {w}x{h} format {}, depth {dw}x{dh} (used {used:?}), fov {fov_deg}, eyes {eye_w}x{eye_h}, {stereo:?}", format.0);
        let (lo, hi) = depth
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(*d), hi.max(*d)));
        println!("depth values from {lo} to {hi}");

        // SAFETY: Direct3D 12 calls on objects made here.
        unsafe {
            LoadLibraryW(w!("d3d12.dll")).unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            let mut renderer = Renderer::new(&device).unwrap();
            let queue = renderer.queue().clone();

            let color_tex = upload(&device, &queue, w, h, format, &color);
            let depth_bytes: Vec<u8> = depth.iter().flat_map(|d| d.to_le_bytes()).collect();
            let depth_tex = upload(&device, &queue, dw, dh, DXGI_FORMAT_R32_FLOAT, &depth_bytes);
            let target = |w: u32, h: u32| {
                committed(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &tex_desc(
                        w,
                        h,
                        DXGI_FORMAT_R8G8B8A8_UNORM,
                        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ),
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )
            };
            let (left, right, both) = (
                target(eye_w, eye_h),
                target(eye_w, eye_h),
                target(eye_w, eye_h),
            );
            renderer
                .set_eye_targets(
                    [&[left.as_raw()], &[right.as_raw()]],
                    DXGI_FORMAT_R8G8B8A8_UNORM,
                    eye_w,
                    eye_h,
                )
                .unwrap();
            renderer
                .set_targets(&[both.as_raw()], DXGI_FORMAT_R8G8B8A8_UNORM, eye_w, eye_h)
                .unwrap();

            let copy_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let mut frame = Frame {
                tex: color_tex,
                slot: 0,
                fence_value: 0,
                serial: 1,
                width: w,
                height: h,
                format,
                head_driven: true,
                pose_seq: 0,
                ui: None,
                fov_deg,
                depth: Some(Depth {
                    frame: None,
                    tex: depth_tex,
                    serial: 1,
                    size: (dw, dh),
                    used,
                    made: std::time::Instant::now(),
                    motion: None,
                    jitter: [0.0; 2],
                    mv_scale: [1.0; 2],
                }),
                eye: eye_of_dump,
                stamp: 0,
                cam: None,
                aspect,
                shift: [0.0; 2],
            };
            // The other eye's last picture, from its own dump (same sizes).
            let other: Option<Frame> = other_dump.as_ref().map(|dir| {
                let info = std::fs::read_to_string(dir.join("estereo_info.txt")).unwrap();
                let name = |k: &str| {
                    info.lines()
                        .find_map(|l| {
                            l.split_once('=')
                                .filter(|(a, _)| a.trim() == k)
                                .map(|(_, v)| v.trim().to_string())
                        })
                        .unwrap()
                };
                let get = |k: &str| info_value(&info, k).unwrap() as u32;
                let c = std::fs::read(dir.join(name("color"))).unwrap();
                let d = std::fs::read(dir.join(name("depth"))).unwrap();
                let (ow, oh, odw, odh) = (
                    get("color_width"),
                    get("color_height"),
                    get("depth_width"),
                    get("depth_height"),
                );
                assert_eq!(
                    (ow, oh, odw, odh),
                    (w, h, dw, dh),
                    "the other dump has other sizes"
                );
                Frame {
                    tex: upload(&device, &queue, w, h, format, &c),
                    slot: 1,
                    fence_value: 0,
                    serial: 0,
                    width: w,
                    height: h,
                    format,
                    head_driven: true,
                    pose_seq: 0,
                    ui: None,
                    fov_deg,
                    depth: Some(Depth {
                        frame: None,
                        tex: upload(&device, &queue, dw, dh, DXGI_FORMAT_R32_FLOAT, &d),
                        serial: 0,
                        size: (dw, dh),
                        used: (get("depth_used_width"), get("depth_used_height")),
                        made: std::time::Instant::now(),
                        motion: None,
                        jitter: [0.0; 2],
                        mv_scale: [1.0; 2],
                    }),
                    eye: 3 - eye_of_dump.clamp(1, 2),
                    stamp: 0,
                    cam: None,
                    aspect,
                    shift: [0.0; 2],
                }
            });
            let mut value = 0u64;
            let mut shot = |renderer: &mut Renderer,
                            frame: &Frame,
                            other: Option<&Frame>,
                            how: &Stereo,
                            name: &str| {
                assert!(renderer.ready());
                value += 1;
                let started = std::time::Instant::now();
                renderer
                    .draw_stereo([0, 0], frame, other, how, None, &copy_fence, value)
                    .unwrap();
                assert!(renderer.wait_idle(20_000));
                println!(
                    "{name}: both eyes drawn in {:.2} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                for (eye, tex) in [("izq", &left), ("der", &right)] {
                    write_bmp(
                        &out.join(format!("{name}_{eye}.bmp")),
                        eye_w,
                        eye_h,
                        &download(&device, &queue, tex, D3D12_RESOURCE_STATE_RENDER_TARGET),
                    );
                }
            };
            shot(&mut renderer, &frame, None, &stereo, "estereo");
            // Timed again now that the pipelines are warm.
            shot(&mut renderer, &frame, None, &stereo, "estereo");
            shot(
                &mut renderer,
                &frame,
                None,
                &Stereo {
                    show_depth: true,
                    ..stereo
                },
                "profundidad",
            );
            if eye_of_dump != 0 {
                let alt = Stereo {
                    alternate: true,
                    ..stereo
                };
                // The gaps filled as before (no picture of the other eye) and with it.
                shot(&mut renderer, &frame, None, &alt, "alternos_sin_previo");
                if let Some(o) = other.as_ref() {
                    shot(&mut renderer, &frame, Some(o), &alt, "alternos");
                    shot(
                        &mut renderer,
                        &frame,
                        Some(o),
                        &Stereo { pure: true, ..alt },
                        "alternos_puros",
                    );
                }
            }
            frame.depth = None;
            shot(&mut renderer, &frame, None, &stereo, "sin_profundidad");
            assert!(renderer.ready());
            renderer
                .draw(0, &frame, None, &copy_fence, value + 1)
                .unwrap();
            assert!(renderer.wait_idle(20_000));
            write_bmp(
                &out.join("mono.bmp"),
                eye_w,
                eye_h,
                &download(&device, &queue, &both, D3D12_RESOURCE_STATE_RENDER_TARGET),
            );
        }
    }
}

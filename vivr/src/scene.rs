//! The game's cutscenes around the head (`scenes_3d`, 0.9.200).
//!
//! Until now the view was given up in a cutscene and the headset showed it on a flat screen. Now the
//! player is in it: the frame the game's viewport is made from (viewport.rs) keeps the PLACE of the
//! scene's camera, and gets the way the head looks, the headset's field of view, the head's movement
//! and no depth of field. The rest is as in play: each frame is drawn for one eye, with its pose, and
//! the host shows it around the head.
//!
//! What a scene looks like from inside, as **larp-vr** 0.9.42 by egaliTechnology does it
//! (https://github.com/egaliTechnology/larp-vr, `crates/larp-hle/src/vrcam.rs`, GPL-3.0-or-later):
//! the horizon stays level, the height of the look is the head's alone, and the view's heading does
//! not turn with the scene's camera, unless that camera goes far from it (its `FpAnchor`). Changed for
//! this mod (28-12-2026):
//! - every cut is found (a jump of the camera's place or heading; there only one of its heading by
//!   more than 69 degrees), and the new shot starts in front of where the player looks, from the
//!   very place it is filmed from;
//! - the field of view is the headset's in every shot, narrow ones too (there from 30 degrees on);
//! - a shot filmed steeply from above or below starts tilted that way (`scenes_tilt`, 0.9.202; there
//!   what it shows stays under the view, or over it), and stays so until the next one;
//! - a frame that comes back with our own view in it (the frozen one of the synced eyes) is not taken
//!   for the scene's camera.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// How the player looks and stands, and what to draw with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The head's right, forward, up (z up; a heading of 0 is the headset's own).
    pub axes: [[f32; 3]; 3],
    /// Where the head is (m, the same axes), when the headset says.
    pub at: Option<[f32; 3]>,
    /// Vertical field of view (degrees) and near plane (m).
    pub fov: f32,
    pub near: f32,
    /// The headset pose it was made with (0: none).
    pub seq: u32,
}

static ON: AtomicBool = AtomicBool::new(true);

/// The setting `scenes_3d`.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

static SHOTS_3D: AtomicBool = AtomicBool::new(true);

/// The setting `shots_3d` (0.9.211): the game's shots that are no cutscene are drawn so too.
pub fn set_shots(on: bool) {
    SHOTS_3D.store(on, Ordering::Relaxed);
}

pub fn shots() -> bool {
    SHOTS_3D.load(Ordering::Relaxed)
}

static TILT: AtomicBool = AtomicBool::new(true);

/// The setting `scenes_tilt`: shots filmed from above or below start turned that way.
pub fn set_tilt(on: bool) {
    TILT.store(on, Ordering::Relaxed);
}

pub fn tilt() -> bool {
    TILT.load(Ordering::Relaxed)
}

/// A scene is on and is to be drawn around the head: the per-call update gives the view meanwhile.
static LIVE: AtomicBool = AtomicBool::new(false);

pub fn live() -> bool {
    LIVE.load(Ordering::Acquire)
}

/// A scene starts, or is over.
pub fn set_live(live: bool) {
    if live {
        restart();
        FRAMES.store(0, Ordering::Relaxed);
        SHOTS.store(0, Ordering::Relaxed);
    }
    LIVE.store(live, Ordering::Release);
    if !live {
        set(None);
    }
}

// --- The view, from the per-call update to the game's render path ---------------------------------

const WORDS: usize = 16;
const SLOTS: usize = 4;
/// Written in turn (one writer: under `FRAME`), so that the render path never waits.
static VIEW: [[AtomicU32; WORDS]; SLOTS] = [const { [const { AtomicU32::new(0) }; WORDS] }; SLOTS];
static VIEW_N: AtomicU32 = AtomicU32::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);

/// The view for the frames from now on; `None`: they are the game's.
pub fn set(view: Option<View>) {
    let Some(v) = view.filter(|v| {
        v.axes
            .iter()
            .flatten()
            .chain(v.at.iter().flatten())
            .all(|x| x.is_finite())
            && (1.0..=170.0).contains(&v.fov)
            && (0.001..1.0).contains(&v.near)
    }) else {
        WANTED.store(false, Ordering::Release);
        return;
    };
    let n = VIEW_N.load(Ordering::Relaxed).wrapping_add(1);
    let mut w = [0u32; WORDS];
    for (to, from) in w.iter_mut().zip(v.axes.iter().flatten()) {
        *to = from.to_bits();
    }
    w[9] = u32::from(v.at.is_some());
    for (to, from) in w[10..13].iter_mut().zip(v.at.unwrap_or_default()) {
        *to = from.to_bits();
    }
    (w[13], w[14], w[15]) = (v.fov.to_bits(), v.near.to_bits(), v.seq);
    for (to, from) in VIEW[n as usize % SLOTS].iter().zip(w) {
        to.store(from, Ordering::Release);
    }
    VIEW_N.store(n, Ordering::Release);
    WANTED.store(true, Ordering::Release);
}

/// The frames are to be drawn from the head.
pub fn wanted() -> bool {
    WANTED.load(Ordering::Acquire)
}

fn view() -> Option<View> {
    for _ in 0..4 {
        if !wanted() {
            return None;
        }
        let n = VIEW_N.load(Ordering::Acquire);
        let slot = &VIEW[n as usize % SLOTS];
        let w: [u32; WORDS] = core::array::from_fn(|k| slot[k].load(Ordering::Acquire));
        // Its slot is written again only after all the others.
        if VIEW_N.load(Ordering::Acquire).wrapping_sub(n) >= SLOTS as u32 - 1 {
            continue;
        }
        let f = |k: usize| f32::from_bits(w[k]);
        return Some(View {
            axes: core::array::from_fn(|r| core::array::from_fn(|k| f(r * 3 + k))),
            at: (w[9] != 0).then(|| [f(10), f(11), f(12)]),
            fov: f(13),
            near: f(14),
            seq: w[15],
        });
    }
    None
}

// --- Where the view stands in the scene -----------------------------------------------------------

/// A turn of the scene's camera (radians) or a jump of its place (m, besides the way it was going)
/// from one frame to the next that is a cut to another shot. A fast pan is 5 degrees a frame at 20
/// frames a second. A camera already on the move may do more: a long frame is a long step (a car at
/// 30 m/s goes 1 m in one of 33 ms and 2 m in the next if that takes 66), up to `CUT_TIMES` its last.
const CUT_TURN: f32 = 0.26;
const CUT_M: f32 = 0.75;
const CUT_TIMES: f32 = 2.0;
/// The first step of a shot says how fast it goes: up to this it is no other cut.
const FIRST_M: f32 = 3.0;
/// Frames with the camera in the same place until it is taken to stand (one is the synced eyes').
const STANDS: u8 = 3;
/// The scene's camera further than this from where the player looks, and going away: the view goes
/// with it, or what is filmed would be out of sight. (larp-vr's is 75 degrees, 1.30 rad; a headset
/// sees some 50 to each side.)
const LEASH: f32 = 0.87;
/// The head's movement in a shot, at most (m).
const REACH: f32 = 1.0;
/// What is filmed this far above or below the level (radians, 20 degrees) is well in sight with a
/// level horizon. Only what a shot has besides is made up for by tilting it, so the ground leans no
/// more than it must.
const LEVEL: f32 = 0.35;
/// The place frames are counted from moves in tiles of this (viewport.rs, `TILE_M`): not a jump.
const TILE_M: f32 = 32.0;

/// The way the view is turned and where it is counted from, in the shot now.
#[derive(Clone, Copy)]
struct Shot {
    set: bool,
    /// The world's heading of the headset's own heading 0.
    turn: f32,
    /// How far the shot is tilted (radians, positive: up), and the headset's own heading it is
    /// tilted along. Both stay for the whole shot: a horizon that moves makes sick.
    tilt: f32,
    along: f32,
    /// Where the head was when the shot began.
    from: Option<[f32; 3]>,
    /// The scene's camera in the frame before, its last step (`None`: none yet in this shot) and its
    /// last turn, and the frames it has not moved for.
    yaw: f32,
    at: [f32; 3],
    step: Option<[f32; 3]>,
    by: f32,
    still: u8,
    /// How far it has turned in this shot, and the furthest to each side (right, left).
    turned: f32,
    furthest: [f32; 2],
}

impl Shot {
    const NEW: Self = Self {
        set: false,
        turn: 0.0,
        tilt: 0.0,
        along: 0.0,
        from: None,
        yaw: 0.0,
        at: [0.0; 3],
        step: None,
        by: 0.0,
        still: 0,
        turned: 0.0,
        furthest: [0.0; 2],
    };

    /// One frame of the scene's camera `game` (rows right, forward, up, place; the fourth of each is
    /// not ours): the same with the player's view in it, and whether a shot began. `None`: no
    /// camera's. `tilt`: a steep shot starts tilted.
    fn frame(&mut self, game: &[f32; 16], v: &View, tilt: bool) -> Option<([f32; 16], bool)> {
        let row = |r: usize| [game[r * 4], game[r * 4 + 1], game[r * 4 + 2]];
        let (yaw, at) = (heading(row(1), row(2))?, row(3));
        let head = heading(v.axes[1], v.axes[2])?;
        let step: [f32; 3] = core::array::from_fn(|k| {
            let d = at[k] - self.at[k];
            if k < 2 {
                d - libm::roundf(d / TILE_M) * TILE_M
            } else {
                d
            }
        });
        let by = wrap(yaw - self.yaw);
        let jumped = match self.step {
            Some(last) => {
                let more = length(core::array::from_fn(|k| step[k] - last[k]));
                more > (length(last) * CUT_TIMES).clamp(CUT_M, FIRST_M)
            }
            None => length(step) > FIRST_M,
        };
        let turned = (by - self.by).abs() > (self.by.abs() * CUT_TIMES).max(CUT_TURN);
        // (The synced eyes' frozen frame has the same camera again: nothing moved.)
        let still = self.set && by == 0.0 && step == [0.0; 3];
        let cut = !self.set || !still && (turned || jumped);
        if cut {
            *self = Self {
                set: true,
                turn: wrap(yaw - head),
                tilt: if tilt { beyond_level(game[6]) } else { 0.0 },
                along: head,
                from: v.at,
                yaw,
                at,
                ..Self::NEW
            };
        } else if still {
            self.still = self.still.saturating_add(1);
            if self.still >= STANDS {
                (self.step, self.by) = (Some([0.0; 3]), 0.0);
            }
        } else {
            // Only what goes further than ever in this shot: a camera that shakes would turn the view
            // a little with each shake.
            self.turned += by;
            let more = if self.turned > self.furthest[1] {
                self.turned - core::mem::replace(&mut self.furthest[1], self.turned)
            } else if self.turned < self.furthest[0] {
                self.turned - core::mem::replace(&mut self.furthest[0], self.turned)
            } else {
                0.0
            };
            let away = wrap(self.turn + head - yaw);
            if away.abs() > LEASH && more * away < 0.0 {
                self.turn = wrap(self.turn + more);
            }
            (self.yaw, self.at, self.step) = (yaw, at, Some(step));
            (self.by, self.still) = (by, 0);
        }
        if self.from.is_none() {
            self.from = v.at;
        }
        let (s, c) = libm::sincosf(self.turn);
        let (st, ct) = libm::sincosf(self.tilt);
        let (sa, ca) = libm::sincosf(self.along);
        // The tilt is about the level line across the way the shot began, in the headset's own axes:
        // the view may be turned later (the leash) without leaning to a side.
        let to_world = |a: [f32; 3]| {
            let (x, y) = (a[0] * ca + a[1] * sa, a[1] * ca - a[0] * sa);
            let (y, z) = (y * ct - a[2] * st, y * st + a[2] * ct);
            let (x, y) = (x * ca - y * sa, x * sa + y * ca);
            [x * c - y * s, x * s + y * c, z]
        };
        let moved = match (v.at, self.from) {
            (Some(now), Some(from)) => {
                let d: [f32; 3] = core::array::from_fn(|k| now[k] - from[k]);
                let k = REACH / length(d).max(REACH);
                to_world(d.map(|x| x * k))
            }
            _ => [0.0; 3],
        };
        let mut out = *game;
        for (r, axis) in v.axes.iter().enumerate() {
            out[r * 4..r * 4 + 3].copy_from_slice(&to_world(*axis));
        }
        for (k, by) in moved.iter().enumerate() {
            out[12 + k] = at[k] + by;
        }
        out.iter().all(|x| x.is_finite()).then_some((out, cut))
    }
}

/// How much steeper than `LEVEL` something looks (radians, positive: up), from the height of its
/// forward axis.
fn beyond_level(up: f32) -> f32 {
    let pitch = libm::asinf(up.clamp(-1.0, 1.0));
    pitch - pitch.clamp(-LEVEL, LEVEL)
}

fn length(v: [f32; 3]) -> f32 {
    libm::sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
}

fn wrap(a: f32) -> f32 {
    let t = core::f32::consts::TAU;
    a - libm::roundf(a / t) * t
}

/// The heading (radians, 0 along +y, positive to the left) of something that looks along `forward`
/// with its top along `up`: from the top where it looks nearly straight up or down.
fn heading(forward: [f32; 3], up: [f32; 3]) -> Option<f32> {
    let flat = |v: [f32; 3]| libm::sqrtf(v[0] * v[0] + v[1] * v[1]);
    let v = if flat(forward) > 0.2 {
        forward
    } else if forward[2] < 0.0 {
        up
    } else {
        up.map(|x| -x)
    };
    let h = libm::atan2f(-v[0], v[1]);
    (h.is_finite() && flat(v) > 0.05).then_some(h)
}

// --- On the game's render path --------------------------------------------------------------------

/// The shot, and the scene's camera in the last frame that was the game's. Only with `BUSY` taken.
struct Kept(UnsafeCell<(Shot, Option<[f32; 16]>)>);
// SAFETY: only reached in `put`, with `BUSY` taken.
unsafe impl Sync for Kept {}
static KEPT: Kept = Kept(UnsafeCell::new((Shot::NEW, None)));
static BUSY: AtomicBool = AtomicBool::new(false);
static RESTART: AtomicBool = AtomicBool::new(false);
/// Frames drawn from the head in this scene, and the shots seen; for the log.
static FRAMES: AtomicU32 = AtomicU32::new(0);
static SHOTS: AtomicU32 = AtomicU32::new(0);

/// The next frame starts as a new shot: in front of where the player looks (also the recentre key).
pub fn restart() {
    RESTART.store(true, Ordering::Release);
}

/// The frame of the scene's camera `game` as the player sees it, with the view it was made with.
/// `ours`: the frame is not the game's but what this mod left in its global camera.
pub fn put(game: &[f32; 16], ours: bool) -> Option<([f32; 16], View)> {
    let v = view()?;
    if BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `BUSY` is ours until the store below.
    let (shot, kept) = unsafe { &mut *KEPT.0.get() };
    if RESTART.swap(false, Ordering::AcqRel) {
        (*shot, *kept) = (Shot::NEW, None);
    }
    if !ours {
        *kept = Some(*game);
    }
    let done = kept.as_ref().and_then(|g| shot.frame(g, &v, tilt()));
    BUSY.store(false, Ordering::Release);
    let (out, cut) = done?;
    FRAMES.fetch_add(1, Ordering::Relaxed);
    if cut {
        SHOTS.fetch_add(1, Ordering::Relaxed);
    }
    Some((out, v))
}

// --- What each frame was, for finding faults (`scene_trace`) --------------------------------------

/// Words of a line: time (us), eye, ours, cut, the game's clock (ms), the scene's camera (place,
/// heading, height of its look), the view's heading and the pose it was drawn with.
const TRACE_WORDS: usize = 12;
const TRACE_LINES: usize = 1024;
static TRACE_ON: AtomicBool = AtomicBool::new(false);
static TRACE: [[AtomicU32; TRACE_WORDS]; TRACE_LINES] =
    [const { [const { AtomicU32::new(0) }; TRACE_WORDS] }; TRACE_LINES];
static TRACE_N: AtomicU32 = AtomicU32::new(0);
static TRACE_SAID: AtomicU32 = AtomicU32::new(0);

/// The setting `scene_trace` (for developers: a log line for every frame of a scene).
pub fn set_trace(on: bool) {
    TRACE_ON.store(on, Ordering::Relaxed);
}

/// A frame of a scene, on the render path: only memory is written.
pub fn trace(eye: u32, game: &[f32; 16], out: &[f32; 16], ours: bool, seq: u32) {
    if !TRACE_ON.load(Ordering::Relaxed) {
        return;
    }
    let n = TRACE_N.load(Ordering::Relaxed);
    let head = |m: &[f32; 16]| heading([m[4], m[5], m[6]], [m[8], m[9], m[10]]).unwrap_or(9.0);
    let w = [
        viper_rt::sys::now_us() as u32,
        eye,
        u32::from(ours),
        SHOTS.load(Ordering::Relaxed),
        crate::synced::clock_ms(),
        game[12].to_bits(),
        game[13].to_bits(),
        game[14].to_bits(),
        head(game).to_bits(),
        game[6].to_bits(),
        head(out).to_bits(),
        seq,
    ];
    for (to, from) in TRACE[n as usize % TRACE_LINES].iter().zip(w) {
        to.store(from, Ordering::Relaxed);
    }
    TRACE_N.store(n.wrapping_add(1), Ordering::Release);
}

/// The lines not said yet, for the log (away from the render path).
pub fn traced(mut say: impl FnMut(core::fmt::Arguments<'_>)) {
    if !TRACE_ON.load(Ordering::Relaxed) {
        return;
    }
    let n = TRACE_N.load(Ordering::Acquire);
    let from = TRACE_SAID
        .swap(n, Ordering::Relaxed)
        .max(n.saturating_sub(TRACE_LINES as u32 / 2));
    for i in from..n {
        let l = &TRACE[i as usize % TRACE_LINES];
        let u = |k: usize| l[k].load(Ordering::Relaxed);
        let f = |k: usize| f32::from_bits(u(k));
        say(format_args!(
            "vr trace: {i} t {} eye {} ours {} shot {} clock {} at {:.4} {:.4} {:.4} yaw {:.5} up {:.5} view {:.5} pose {}",
            u(0), u(1), u(2), u(3), u(4), f(5), f(6), f(7), f(8), f(9), f(10), u(11)
        ));
    }
}

/// The frames drawn from the head in the scene so far, and its shots.
pub fn counts() -> (u32, u32) {
    (
        FRAMES.load(Ordering::Relaxed),
        SHOTS.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Shot {
        /// As [`Shot::frame`] with `scenes_tilt` on.
        fn see(&mut self, game: &[f32; 16], v: &View) -> Option<([f32; 16], bool)> {
            self.frame(game, v, true)
        }
    }

    /// Axes looking along the heading `yaw` and up by `pitch` (radians).
    fn axes(yaw: f32, pitch: f32) -> [[f32; 3]; 3] {
        let ((s, c), (sp, cp)) = (yaw.sin_cos(), pitch.sin_cos());
        [[c, s, 0.0], [-s * cp, c * cp, sp], [s * sp, -c * sp, cp]]
    }

    fn camera(yaw: f32, pitch: f32, at: [f32; 3]) -> [f32; 16] {
        let mut m = [7.0; 16];
        for (r, a) in axes(yaw, pitch).iter().chain([&at]).enumerate() {
            m[r * 4..r * 4 + 3].copy_from_slice(a);
        }
        m
    }

    fn head(yaw: f32, pitch: f32, at: [f32; 3]) -> View {
        View {
            axes: axes(yaw, pitch),
            at: Some(at),
            fov: 95.0,
            near: 0.05,
            seq: 2,
        }
    }

    fn look(m: &[f32; 16]) -> (f32, f32) {
        let h = heading([m[4], m[5], m[6]], [m[8], m[9], m[10]]).unwrap();
        (h, m[6].asin())
    }

    fn near(a: f32, b: f32) -> bool {
        wrap(a - b).abs() < 1e-3
    }

    #[test]
    fn a_shot_starts_in_front_from_where_it_is_filmed() {
        let mut s = Shot::NEW;
        let game = camera(2.0, -0.3, [10.0, 20.0, 30.0]);
        let (m, cut) = s
            .see(&game, &head(-1.1, 0.2, [0.3, 0.4, 1.6]))
            .expect("a camera");
        assert!(cut);
        let (yaw, pitch) = look(&m);
        // The scene's heading; the height of the look is the head's.
        assert!(near(yaw, 2.0) && near(pitch, 0.2), "{yaw} {pitch}");
        assert_eq!(m[12..15], [10.0, 20.0, 30.0]);
        // The fourth of each row is the game's.
        assert!([3, 7, 11, 15].iter().all(|&k| m[k] == 7.0));
    }

    #[test]
    fn the_head_turns_and_moves_the_view() {
        let mut s = Shot::NEW;
        let game = camera(1.0, 0.0, [0.0, 0.0, 5.0]);
        s.see(&game, &head(0.5, 0.0, [0.0, 0.0, 1.6])).unwrap();
        // 0.4 to the left, and 0.2 m along the headset's own heading.
        let fwd = axes(0.5, 0.0)[1].map(|x| x * 0.2);
        let v = head(0.9, 0.0, [fwd[0], fwd[1], 1.7]);
        let (m, cut) = s.see(&game, &v).unwrap();
        assert!(!cut && near(look(&m).0, 1.4));
        let want = axes(1.0, 0.0)[1].map(|x| x * 0.2);
        assert!((m[12] - want[0]).abs() < 1e-4 && (m[13] - want[1]).abs() < 1e-4);
        assert!((m[14] - 5.1).abs() < 1e-4);
        // Never far from where the scene is filmed.
        let (m, _) = s.see(&game, &head(0.9, 0.0, [9.0, 0.0, 1.6])).unwrap();
        assert!((length([m[12], m[13], m[14] - 5.0]) - REACH).abs() < 1e-3);
    }

    #[test]
    fn a_shot_from_above_starts_tilted_and_stays_so() {
        for (pitch, tilt) in [(-1.1, -1.1 + LEVEL), (0.9, 0.9 - LEVEL), (-0.3, 0.0)] {
            let mut s = Shot::NEW;
            let game = camera(2.0, pitch, [1.0, 2.0, 3.0]);
            let v = |yaw, pitch| head(yaw, pitch, [0.0; 3]);
            let (m, _) = s.see(&game, &v(-1.1, 0.0)).unwrap();
            let (yaw, seen) = look(&m);
            assert!(near(yaw, 2.0) && near(seen, tilt), "{yaw} {seen}");
            // Not leaning to a side, and still three axes at right angles.
            assert!(m[2].abs() < 1e-3);
            for (a, b, want) in [
                (0, 0, 1.0),
                (4, 4, 1.0),
                (8, 8, 1.0),
                (0, 4, 0.0),
                (4, 8, 0.0),
            ] {
                let dot: f32 = (0..3).map(|k| m[a + k] * m[b + k]).sum();
                assert!((dot - want).abs() < 1e-3);
            }
            // The head looks up and down from there, and the camera's own height changes nothing.
            let (m, cut) = s
                .see(&camera(2.0, pitch + 0.2, [1.0, 2.0, 3.0]), &v(-1.1, 0.2))
                .unwrap();
            assert!(!cut && near(look(&m).1, tilt + 0.2));
            // The next shot is level again.
            let (m, cut) = s
                .see(&camera(0.0, 0.0, [9.0, 9.0, 3.0]), &v(-1.1, 0.0))
                .unwrap();
            assert!(cut && near(look(&m).1, 0.0));
        }
        // Turned with the camera (the leash), it does not lean to a side.
        let mut s = Shot::NEW;
        let v = head(0.6, 0.0, [0.0; 3]);
        for n in 0..40 {
            let (m, _) = s.see(&camera(n as f32 * 0.05, -1.0, [0.0; 3]), &v).unwrap();
            assert!(m[2].abs() < 1e-3 && near(look(&m).1, -1.0 + LEVEL));
        }
        // The setting off: level, as larp-vr.
        let m = Shot::NEW.frame(&camera(0.0, -1.1, [0.0; 3]), &v, false);
        assert!(near(look(&m.unwrap().0).1, 0.0));
    }

    #[test]
    fn a_pan_does_not_turn_the_view_until_far() {
        let mut s = Shot::NEW;
        let v = head(0.0, 0.0, [0.0; 3]);
        let mut yaw = 0.0;
        let mut seen = 0.0;
        for _ in 0..40 {
            let (m, _) = s.see(&camera(yaw, 0.0, [0.0; 3]), &v).unwrap();
            seen = look(&m).0;
            if yaw < LEASH {
                assert!(near(seen, 0.0), "at {yaw} the view turned to {seen}");
            }
            yaw += 0.05;
        }
        // Then it goes with the camera, no further than the leash from it.
        let off = wrap(yaw - 0.05 - seen);
        assert!((LEASH - 0.06..LEASH + 0.01).contains(&off), "{off}");
        // And stays as the camera comes back.
        let (m, _) = s.see(&camera(yaw - 0.10, 0.0, [0.0; 3]), &v).unwrap();
        assert!(near(look(&m).0, seen));
    }

    #[test]
    fn cuts_are_found_and_travelling_is_not_one() {
        let v = head(0.3, 0.0, [0.0; 3]);
        let mut s = Shot::NEW;
        // A camera that goes at 30 m/s: one shot.
        let cuts = (0..30)
            .filter(|&n| {
                s.see(&camera(0.0, 0.0, [n as f32 * 1.5, 0.0, 0.0]), &v)
                    .unwrap()
                    .1
            })
            .count();
        assert_eq!(cuts, 1);
        // The world's origin moved by a tile meanwhile.
        let mut s = Shot::NEW;
        for _ in 0..2 {
            s.see(&camera(0.0, 0.0, [40.0, 3.0, 0.0]), &v).unwrap();
        }
        assert!(!s.see(&camera(0.0, 0.0, [8.0, 3.0, 0.0]), &v).unwrap().1);
        // Two people talking, filmed by turns; and only a step to the side.
        let (m, cut) = s.see(&camera(2.5, 0.0, [9.0, 5.0, 0.0]), &v).unwrap();
        assert!(cut && near(look(&m).0, 2.5));
        s.see(&camera(2.5, 0.0, [9.01, 5.0, 0.0]), &v).unwrap();
        assert!(s.see(&camera(2.5, 0.0, [10.0, 5.0, 0.0]), &v).unwrap().1);
    }

    #[test]
    fn a_long_frame_is_not_a_cut() {
        // Looking aside, in a car: a frame that takes twice as long, a stop, and off again.
        for speed in [15.0, 25.0, 40.0] {
            let mut s = Shot::NEW;
            let (ahead, aside) = (head(0.0, 0.0, [0.0; 3]), head(0.7, 0.0, [0.0; 3]));
            let mut x = 0.0;
            let mut go = |s: &mut Shot, dt: f32, v: &View| {
                x += speed * dt;
                s.see(&camera(0.0, 0.0, [0.0, x, 0.0]), v).unwrap()
            };
            assert!(go(&mut s, 0.0, &ahead).1);
            for dt in [0.033, 0.033, 0.066, 0.033, 0.033, 0.0, 0.0, 0.0, 0.0, 0.01] {
                let (m, cut) = go(&mut s, dt, &aside);
                assert!(!cut && near(look(&m).0, 0.7), "{speed} m/s, {dt} s");
            }
        }
        // Stood still: now a small jump is another shot.
        let v = head(0.0, 0.0, [0.0; 3]);
        let mut s = Shot::NEW;
        for x in [0.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0] {
            s.see(&camera(0.0, 0.0, [x, 0.0, 0.0]), &v).unwrap();
        }
        assert!(s.see(&camera(0.0, 0.0, [3.0, 0.0, 0.0]), &v).unwrap().1);
    }

    #[test]
    fn a_camera_that_shakes_does_not_turn_the_view() {
        let mut s = Shot::NEW;
        s.see(&camera(0.0, 0.0, [0.0; 3]), &head(0.0, 0.0, [0.0; 3]))
            .unwrap();
        let v = head(1.2, 0.0, [0.0; 3]);
        for n in 0..300 {
            let shake = (n as f32 * 0.3).sin() * 0.005;
            let (m, _) = s.see(&camera(shake, 0.0, [0.0; 3]), &v).unwrap();
            assert!((look(&m).0 - 1.2).abs() < 0.006, "frame {n}");
        }
    }

    #[test]
    fn the_frozen_frame_changes_nothing() {
        let v = head(0.0, 0.0, [0.0; 3]);
        let mut s = Shot::NEW;
        let mut cuts = 0;
        for n in 0..20 {
            // 0.7 m a step, twice each frame, as with the synced eyes.
            let game = camera(0.0, 0.0, [n as f32 * 0.7, 0.0, 0.0]);
            for _ in 0..2 {
                cuts += u32::from(s.see(&game, &v).unwrap().1);
            }
        }
        assert_eq!(cuts, 1);
    }

    #[test]
    fn a_camera_that_looks_straight_down_has_a_heading() {
        for yaw in [-2.0, 0.0, 1.0] {
            for pitch in [-1.55, 1.55] {
                let [_, f, u] = axes(yaw, pitch);
                assert!(near(heading(f, u).unwrap(), yaw));
            }
        }
        assert!(heading([0.0; 3], [0.0; 3]).is_none());
        let mut s = Shot::NEW;
        assert!(s.see(&[0.0; 16], &head(0.0, 0.0, [0.0; 3])).is_none());
    }

    #[test]
    fn the_view_goes_across_whole() {
        // (One test for all that uses the module's own state.)
        assert!(view().is_none() && put(&camera(0.0, 0.0, [0.0; 3]), false).is_none());
        let v = head(0.4, -0.3, [1.0, 2.0, 3.0]);
        for n in 1..=9 {
            set(Some(View { seq: n, ..v }));
            assert_eq!(view(), Some(View { seq: n, ..v }));
        }
        // Our own view come back is not the scene's camera: the last one of the game's is.
        restart();
        let first = put(&camera(1.0, 0.0, [5.0, 0.0, 0.0]), false).unwrap().0;
        let again = put(&first, true).unwrap().0;
        assert_eq!(first, again);
        restart();
        assert!(put(&first, true).is_none());
        set(Some(View { fov: f32::NAN, ..v }));
        assert!(!wanted());
    }
}

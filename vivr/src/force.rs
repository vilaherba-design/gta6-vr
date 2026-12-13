//! A sweep that forces, with empty hands, what the game sets while aiming a weapon (Ctrl+Numpad6).
//!
//! With a weapon in the hands the aim makes the ped walk back and sideways facing the view
//! (strafe.rs); with empty hands the game ignores it. probe.rs lists the bytes of the ped's
//! components that follow the aim only with a weapon. One of them, or a few together, may be the
//! switch. This sweep tries them: for each test the mod walks the ped to a side itself (the A or
//! D key, in turns, so the ped stays about where it was; Darner's keyboard and mouse must be on),
//! waits for the body to turn to that side, then writes the "aiming" values on every hook call
//! for a moment and measures whether the body turned back to the view. Then it puts back what
//! was there.
//!
//! The tests: nothing (for comparison), then per kind of component all its fields together and
//! each one alone, then all the kinds together; first without and then with the aim button
//! held. The kinds whose fields look like plain flags and small numbers come first; the three
//! with floats and name hashes ([`RISKY`]) and "all" come last, because a wrong value there may
//! close the game. Fields that read as pointers are never written.
//!
//! Every test logs a line before it writes (so the log says what was on if the game closes)
//! and a line with what it measured. `force_from`, `force_skip` and `force_aim` in the mod's
//! settings pick up a sweep after such a close.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::probe::Hit;

/// How long the ped walks before the values are written, how long they are held, and the pause
/// with no key before the next test.
const WALK_US: u64 = 800_000;
const FORCE_US: u64 = 900_000;
const REST_US: u64 = 400_000;
/// The least time between two measurements, and the end of the holding that counts.
const SAMPLE_US: u64 = 50_000;
const TAIL_US: u64 = 300_000;
/// The body counts as turned to the side from here (degrees from the view), and as facing the
/// view up to here; slower than `MOVING` (m/s) the ped stands.
const TURNED: f32 = 50.0;
const FACING: f32 = 30.0;
const MOVING: f32 = 0.3;

/// The kinds tried first, in this order (fewest and plainest fields first).
const FIRST: [u16; 15] = [70, 51, 53, 64, 32, 22, 19, 6, 37, 33, 41, 12, 20, 30, 50];
/// The kinds full of floats, name hashes and pointers: tried last.
const RISKY: [u16; 3] = [75, 28, 44];

/// Bytes side by side that follow the aim: at most four, within one aligned group of four.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub kind: u16,
    pub off: u32,
    pub addr: usize,
    pub len: usize,
    pub idle: [u8; 4],
    pub aim: [u8; 4],
    pub pointer: bool,
}

impl Field {
    pub fn name(&self) -> String {
        alloc::format!("k{}+{:#x}", self.kind, self.off)
    }

    /// Where its component starts.
    fn base(&self) -> usize {
        self.addr - self.off as usize
    }
}

fn hex(v: &[u8]) -> String {
    v.iter().map(|b| alloc::format!("{b:02x}")).collect()
}

/// The fields `hits` (in the order of their addresses) make up.
pub fn fields(hits: &[Hit]) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    for h in hits {
        if let Some(f) = out.last_mut() {
            if f.kind == h.kind && f.addr + f.len == h.addr && f.addr & !3 == h.addr & !3 {
                f.idle[f.len] = h.idle;
                f.aim[f.len] = h.aim;
                f.len += 1;
                f.pointer |= h.pointer;
                continue;
            }
        }
        let (mut idle, mut aim) = ([0; 4], [0; 4]);
        idle[0] = h.idle;
        aim[0] = h.aim;
        out.push(Field {
            kind: h.kind,
            off: h.off,
            addr: h.addr,
            len: 1,
            idle,
            aim,
            pointer: h.pointer,
        });
    }
    out
}

/// Which of the two rounds run: without the aim button, with it held, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounds {
    Both,
    Plain,
    Aim,
}

/// The settings of a sweep.
#[derive(Clone, Debug)]
pub struct Options {
    /// The name of the test to start at (as the log gives it, e.g. `k44+0x1a0 aim`); empty: the
    /// first.
    pub from: String,
    /// Names left out: a field's (`k70+0x124`) takes it out of every test, a group's (`k44`,
    /// `safe`, `all`) only that test.
    pub skip: Vec<String>,
    pub rounds: Rounds,
}

impl Options {
    /// From the settings `force_from`, `force_skip` (names apart by commas) and `force_aim`
    /// (`both`, `no`, `yes`).
    pub fn parse(from: Option<&str>, skip: Option<&str>, aim: Option<&str>) -> Options {
        let clean = |v: &str| String::from(v.trim().trim_matches('"').trim()).to_ascii_lowercase();
        Options {
            from: from.map(clean).unwrap_or_default(),
            skip: skip
                .map(clean)
                .unwrap_or_default()
                .split(',')
                .map(|s| String::from(s.trim()))
                .filter(|s| !s.is_empty())
                .collect(),
            rounds: match aim.map(clean).as_deref() {
                Some("no" | "false" | "0" | "off") => Rounds::Plain,
                Some("yes" | "si" | "true" | "1" | "on") => Rounds::Aim,
                _ => Rounds::Both,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Test {
    name: String,
    what: String,
    /// Indexes into the run's fields.
    fields: Vec<usize>,
    aim: bool,
}

/// The tests of a sweep over `fields`, in order (see the module's text).
fn plan(fields: &[Field], opts: &Options) -> Vec<Test> {
    let skipped = |name: &str| opts.skip.iter().any(|s| s == name);
    let usable: Vec<usize> = (0..fields.len())
        .filter(|&i| !fields[i].pointer && !skipped(&fields[i].name()))
        .collect();
    let mut kinds: Vec<u16> = Vec::new();
    for &i in &usable {
        if !kinds.contains(&fields[i].kind) {
            kinds.push(fields[i].kind);
        }
    }
    let rank = |k: u16| match (
        FIRST.iter().position(|&f| f == k),
        RISKY.iter().position(|&r| r == k),
    ) {
        (Some(i), _) => (0, i as u16),
        (None, None) => (1, k),
        (None, Some(i)) => (2, i as u16),
    };
    kinds.sort_by_key(|&k| rank(k));
    let of_kind = |k: u16| {
        usable
            .iter()
            .copied()
            .filter(|&i| fields[i].kind == k)
            .collect::<Vec<usize>>()
    };
    let group = |name: &str, members: Vec<usize>| Test {
        name: String::from(name),
        what: alloc::format!("{} fields", members.len()),
        fields: members,
        aim: false,
    };
    // One kind: all its fields together (when it has several), then each alone.
    let kind_tests = |k: u16, out: &mut Vec<Test>| {
        let members = of_kind(k);
        if members.len() > 1 {
            out.push(group(&alloc::format!("k{k}"), members.clone()));
        }
        for i in members {
            let f = &fields[i];
            out.push(Test {
                name: f.name(),
                what: alloc::format!("{} -> {}", hex(&f.idle[..f.len]), hex(&f.aim[..f.len])),
                fields: alloc::vec![i],
                aim: false,
            });
        }
    };
    let safe_kinds: Vec<u16> = kinds
        .iter()
        .copied()
        .filter(|k| !RISKY.contains(k))
        .collect();
    let mut safe = alloc::vec![Test {
        name: String::from("nothing"),
        what: String::from("no field"),
        fields: Vec::new(),
        aim: false
    }];
    for &k in &safe_kinds {
        kind_tests(k, &mut safe);
    }
    if safe_kinds.len() > 1 {
        safe.push(group(
            "safe",
            usable
                .iter()
                .copied()
                .filter(|&i| !RISKY.contains(&fields[i].kind))
                .collect(),
        ));
    }
    let mut risky = Vec::new();
    for &k in kinds.iter().filter(|k| RISKY.contains(*k)) {
        kind_tests(k, &mut risky);
    }
    if !risky.is_empty() {
        risky.push(group("all", usable.clone()));
    }
    let mut out = Vec::new();
    for stage in [safe, risky] {
        for aim in [false, true] {
            let other = if aim { Rounds::Plain } else { Rounds::Aim };
            if opts.rounds == other {
                continue;
            }
            for t in &stage {
                let name = if aim {
                    alloc::format!("{} aim", t.name)
                } else {
                    t.name.clone()
                };
                if !skipped(&name) && !skipped(&t.name) {
                    out.push(Test {
                        name,
                        aim,
                        ..t.clone()
                    });
                }
            }
        }
    }
    out
}

/// One measurement of the ped: its speed over the ground (m/s), where its body faces measured
/// from the view, and where it moves to measured from its body (degrees; `None` while it stands).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub speed: f32,
    pub body: f32,
    pub to: Option<f32>,
}

/// What a sweep needs of the game and the PC (a stand-in in the tests).
trait Io {
    fn in_front(&self) -> bool;
    fn ped(&self) -> usize;
    /// Where each kind of component of the player's ped starts now.
    fn bases(&self) -> Option<Vec<(u16, usize)>>;
    /// Presses or lets go the key that walks the ped to the left or to the right.
    fn key(&mut self, left: bool, down: bool) -> bool;
    fn aim(&mut self, down: bool) -> bool;
    fn read(&self, addr: usize, out: &mut [u8]);
    fn write(&mut self, addr: usize, bytes: &[u8]);
    fn sample(&mut self) -> Option<Sample>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Rest,
    Walk,
    Force,
}

struct Run {
    ped: usize,
    fields: Vec<Field>,
    tests: Vec<Test>,
    /// The test that is on (or next, while resting), its phase and when the phase ends.
    next: usize,
    phase: Phase,
    until_us: u64,
    /// The side the ped walks to in this test, and what the mod holds down.
    left: bool,
    key_down: bool,
    aim_down: bool,
    /// The test that is on: what its fields held before, which of them the game changed back,
    /// in how many calls of all, the measurement before the writing and those of its end.
    orig: Vec<[u8; 4]>,
    reset: Vec<bool>,
    calls: u32,
    reset_calls: u32,
    before: Option<Sample>,
    tail: Vec<Sample>,
    sample_due_us: u64,
    /// The names of the tests that kept the body facing the view.
    hits: Vec<String>,
    lines: Vec<String>,
    finished: bool,
}

impl Run {
    fn new(ped: usize, fields: Vec<Field>, tests: Vec<Test>, now_us: u64) -> Run {
        Run {
            ped,
            fields,
            tests,
            next: 0,
            phase: Phase::Rest,
            until_us: now_us + REST_US,
            left: true,
            key_down: false,
            aim_down: false,
            orig: Vec::new(),
            reset: Vec::new(),
            calls: 0,
            reset_calls: 0,
            before: None,
            tail: Vec::new(),
            sample_due_us: 0,
            hits: Vec::new(),
            lines: Vec::new(),
            finished: false,
        }
    }

    fn step(&mut self, now_us: u64, io: &mut impl Io) {
        if self.finished {
            return;
        }
        if !io.in_front() {
            return self.end(io, Some("the game's window is not in front"));
        }
        if io.ped() != self.ped {
            return self.end(io, Some("the player's ped changed"));
        }
        match self.phase {
            Phase::Rest if now_us >= self.until_us => self.walk(now_us, io),
            Phase::Walk if now_us >= self.until_us => self.force(now_us, io),
            Phase::Force => {
                self.hold(io);
                if now_us >= self.sample_due_us {
                    self.sample_due_us = now_us + SAMPLE_US;
                    if now_us + TAIL_US >= self.until_us {
                        self.tail.extend(io.sample());
                    }
                }
                if now_us >= self.until_us {
                    self.measured(now_us, io);
                }
            }
            _ => {}
        }
    }

    /// The next test starts: the ped walks to a side.
    fn walk(&mut self, now_us: u64, io: &mut impl Io) {
        let Some(test) = self.tests.get(self.next) else {
            return self.end(io, None);
        };
        // The components must still be where the probe found them.
        let Some(bases) = io.bases() else {
            return self.end(io, Some("the ped's components cannot be read"));
        };
        if test
            .fields
            .iter()
            .any(|&i| !bases.contains(&(self.fields[i].kind, self.fields[i].base())))
        {
            return self.end(io, Some("the ped's components moved"));
        }
        if !io.key(self.left, true) {
            return self.end(io, Some("the key could not be pressed"));
        }
        self.key_down = true;
        self.phase = Phase::Walk;
        self.until_us = now_us + WALK_US;
    }

    /// The ped walks: measure, then write the values.
    fn force(&mut self, now_us: u64, io: &mut impl Io) {
        let test = &self.tests[self.next];
        self.lines.push(alloc::format!(
            "vr force: #{} {}: {}",
            self.next,
            test.name,
            test.what
        ));
        self.before = io.sample();
        self.orig.clear();
        for &i in &test.fields {
            let f = &self.fields[i];
            let mut was = [0; 4];
            io.read(f.addr, &mut was[..f.len]);
            self.orig.push(was);
            io.write(f.addr, &f.aim[..f.len]);
        }
        self.reset = alloc::vec![false; test.fields.len()];
        self.calls = 0;
        self.reset_calls = 0;
        self.tail.clear();
        if test.aim && io.aim(true) {
            self.aim_down = true;
        }
        self.phase = Phase::Force;
        self.until_us = now_us + FORCE_US;
        self.sample_due_us = now_us + SAMPLE_US;
    }

    /// Every call while a test holds its values: writes again what the game changed back.
    fn hold(&mut self, io: &mut impl Io) {
        self.calls += 1;
        let mut any = false;
        for (n, &i) in self.tests[self.next].fields.iter().enumerate() {
            let f = &self.fields[i];
            let mut now = [0; 4];
            io.read(f.addr, &mut now[..f.len]);
            if now[..f.len] != f.aim[..f.len] {
                self.reset[n] = true;
                any = true;
                io.write(f.addr, &f.aim[..f.len]);
            }
        }
        if any {
            self.reset_calls += 1;
        }
    }

    /// Puts back what the fields of the test that is on held, where the game has not written
    /// since, and lets go what is held down.
    fn release(&mut self, io: &mut impl Io) {
        if self.phase == Phase::Force {
            if let Some(test) = self.tests.get(self.next) {
                for (n, &i) in test.fields.iter().enumerate() {
                    let f = &self.fields[i];
                    let mut now = [0; 4];
                    io.read(f.addr, &mut now[..f.len]);
                    if now[..f.len] == f.aim[..f.len] {
                        io.write(f.addr, &self.orig[n][..f.len]);
                    }
                }
            }
        }
        if self.aim_down && io.aim(false) {
            self.aim_down = false;
        }
        if self.key_down && io.key(self.left, false) {
            self.key_down = false;
        }
        self.phase = Phase::Rest;
    }

    /// A test is over: its line, and the pause before the next.
    fn measured(&mut self, now_us: u64, io: &mut impl Io) {
        self.tail.extend(io.sample());
        self.release(io);
        let test = &self.tests[self.next];
        let n = self.tail.len().max(1) as f32;
        let body = self.tail.iter().map(|s| libm::fabsf(s.body)).sum::<f32>() / n;
        let speed = self.tail.iter().map(|s| s.speed).sum::<f32>() / n;
        let deg = |a: Option<f32>| a.map_or(String::from("-"), |a| alloc::format!("{a:.0}"));
        let before = self.before;
        let turned = before.is_some_and(|b| libm::fabsf(b.body) >= TURNED);
        let mark = if self.tail.is_empty() || before.is_none() {
            " NOT MEASURED"
        } else if !turned {
            " (the body had not turned before)"
        } else if body <= FACING && speed > MOVING {
            " HIT"
        } else if body <= FACING
            || speed <= MOVING
            || before.is_some_and(|b| libm::fabsf(libm::fabsf(b.body) - body) > 30.0)
        {
            " CHANGE"
        } else {
            ""
        };
        if mark == " HIT" {
            self.hits.push(test.name.clone());
        }
        self.lines.push(alloc::format!(
            "vr force: #{} {}: body {} -> {:.0} deg from the view, speed {:.2} -> {:.2}, moving {} -> {} from the body; {} calls, {} found a value changed back ({} of {} fields){}",
            self.next,
            test.name,
            deg(before.map(|b| libm::fabsf(b.body))),
            body,
            before.map_or(0.0, |b| b.speed),
            speed,
            deg(before.and_then(|b| b.to)),
            deg(self.tail.last().and_then(|s| s.to)),
            self.calls,
            self.reset_calls,
            self.reset.iter().filter(|r| **r).count(),
            test.fields.len(),
            mark
        ));
        self.next += 1;
        self.left = !self.left;
        self.until_us = now_us + REST_US;
    }

    fn end(&mut self, io: &mut impl Io, why: Option<&str>) {
        self.release(io);
        let hits = if self.hits.is_empty() {
            String::from("none")
        } else {
            self.hits.join(", ")
        };
        self.lines.push(match why {
            Some(why) => alloc::format!(
                "vr force: stopped at #{} of {}: {why}; hits: {hits}",
                self.next,
                self.tests.len()
            ),
            None => alloc::format!("vr force: {} tests done; hits: {hits}", self.tests.len()),
        });
        self.lines.push(String::from("vr force: end"));
        self.finished = true;
    }
}

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
/// The A and D keys: virtual key and scan code.
const KEY_LEFT: (u16, u16) = (0x41, 0x1E);
const KEY_RIGHT: (u16, u16) = (0x44, 0x20);

/// `KEYBDINPUT`.
#[repr(C)]
struct KeyboardInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

/// `INPUT` with its keyboard member (40 bytes in all, as with the mouse member).
#[repr(C)]
struct Input {
    kind: u32,
    key: KeyboardInput,
    rest: u64,
}

type SendInput = unsafe extern "system" fn(u32, *const Input, i32) -> u32;

/// Presses or lets go a key (virtual key, scan code). `false`: the program has no `SendInput`.
pub(crate) fn press(key: (u16, u16), down: bool) -> bool {
    // SAFETY: looks an export up in a loaded system DLL.
    let Some(f) = (unsafe { viper::host::resolve_proc("user32.dll", "SendInput") }) else {
        return false;
    };
    let input = Input {
        kind: INPUT_KEYBOARD,
        key: KeyboardInput {
            vk: key.0,
            scan: key.1,
            flags: if down { 0 } else { KEYEVENTF_KEYUP },
            time: 0,
            extra: 0,
        },
        rest: 0,
    };
    // SAFETY: `SendInput(count, inputs, size of one)` with one well-formed keyboard input.
    let f: SendInput = unsafe { core::mem::transmute::<*const c_void, SendInput>(f) };
    unsafe { f(1, &input, core::mem::size_of::<Input>() as i32) == 1 }
}

/// The game itself.
struct Real {
    sample: fn() -> Option<Sample>,
}

impl Io for Real {
    fn in_front(&self) -> bool {
        viper_rt::win32::focused_window().is_some()
    }

    fn ped(&self) -> usize {
        viper_rt::engine::local_ped()
    }

    fn bases(&self) -> Option<Vec<(u16, usize)>> {
        // SAFETY: the local player's ped right now.
        let parts = unsafe { crate::probe::parts(viper_rt::engine::local_ped()) }.ok()?;
        Some(parts.iter().map(|p| (p.kind, p.addr)).collect())
    }

    fn key(&mut self, left: bool, down: bool) -> bool {
        press(if left { KEY_LEFT } else { KEY_RIGHT }, down)
    }

    fn aim(&mut self, down: bool) -> bool {
        crate::strafe::right_button(down)
    }

    fn read(&self, addr: usize, out: &mut [u8]) {
        // SAFETY: a field of a component of the player's ped: checked readable and writable when
        // the sweep started, and still in its place when this test did.
        unsafe { core::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len()) }
    }

    fn write(&mut self, addr: usize, bytes: &[u8]) {
        // SAFETY: as in `read`.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) }
    }

    fn sample(&mut self) -> Option<Sample> {
        (self.sample)()
    }
}

struct Slot(UnsafeCell<Option<Run>>);
// SAFETY: only reached while `BUSY` is held.
unsafe impl Sync for Slot {}

static BUSY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUN: Slot = Slot(UnsafeCell::new(None));

/// Runs `f` on the sweep, unless another thread is in here.
fn with<R>(f: impl FnOnce(&mut Option<Run>) -> R) -> Option<R> {
    if BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `BUSY` is ours until the store below.
    let r = f(unsafe { &mut *RUN.0.get() });
    BUSY.store(false, Ordering::Release);
    Some(r)
}

fn writable(addr: usize, len: usize) -> bool {
    [addr, addr + len - 1]
        .iter()
        .all(|&a| viper_rt::sys::query(a).is_some_and(|r| r.readable() && r.writable()))
}

/// Whether a sweep is on.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Starts a sweep on the local player's ped (from an action, on the home thread) over what the
/// probe runs found. What it will do, for the log.
pub fn start(now_us: u64, armed: bool, opts: &Options) -> Result<String, String> {
    if viper_rt::win32::focused_window().is_none() {
        return Err(String::from("the game's window is not in front"));
    }
    if armed {
        return Err(String::from(
            "the ped holds a weapon: put it away first (Ctrl+Num9)",
        ));
    }
    let all = fields(&crate::probe::candidates()?);
    let pointers = all.iter().filter(|f| f.pointer).count();
    let found = all.len();
    let usable: Vec<Field> = all
        .into_iter()
        .filter(|f| f.pointer || writable(f.addr, f.len))
        .collect();
    let locked = found - usable.len();
    let mut tests = plan(&usable, opts);
    if !opts.from.is_empty() {
        let Some(at) = tests.iter().position(|t| t.name == opts.from) else {
            return Err(alloc::format!(
                "no test is called '{}' (force_from)",
                opts.from
            ));
        };
        tests.drain(..at);
    }
    let what = alloc::format!(
        "{} tests over {found} fields ({pointers} left out as pointers, {locked} cannot be written, {} names skipped), about {} s",
        tests.len(),
        opts.skip.len(),
        tests.len() as u64 * (WALK_US + FORCE_US + REST_US) / 1_000_000
    );
    let run = Run::new(viper_rt::engine::local_ped(), usable, tests, now_us);
    match with(|r| {
        if r.as_ref().is_some_and(|r| !r.finished) {
            return false;
        }
        *r = Some(run);
        true
    }) {
        Some(true) => {
            ACTIVE.store(true, Ordering::Release);
            Ok(what)
        }
        _ => Err(String::from("a sweep is already on")),
    }
}

/// From every hook call: the sweep's next step. `sample` measures the ped (it is called inside
/// the hook). The lines for the log.
pub fn tick(now_us: u64, sample: fn() -> Option<Sample>) -> Vec<String> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Vec::new();
    }
    with(|r| {
        let Some(run) = r.as_mut() else {
            return Vec::new();
        };
        run.step(now_us, &mut Real { sample });
        let lines = core::mem::take(&mut run.lines);
        if run.finished {
            ACTIVE.store(false, Ordering::Release);
            *r = None;
        }
        lines
    })
    .unwrap_or_default()
}

/// Ends a sweep that is on (the key again, or the mod going): the values go back, the keys up.
/// The lines for the log.
pub fn stop(sample: fn() -> Option<Sample>) -> Vec<String> {
    if !ACTIVE.swap(false, Ordering::AcqRel) {
        return Vec::new();
    }
    // A hook call may be in its step: it is short, so wait for it.
    for _ in 0..1_000_000 {
        let done = with(|r| {
            let mut lines = Vec::new();
            if let Some(run) = r.as_mut() {
                if !run.finished {
                    run.end(
                        &mut Real { sample },
                        Some("stopped by the key or the mod unloading"),
                    );
                }
                lines = core::mem::take(&mut run.lines);
            }
            *r = None;
            lines
        });
        if let Some(lines) = done {
            return lines;
        }
        core::hint::spin_loop();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: u16, base: usize, off: u32, idle: u8, aim: u8) -> Hit {
        Hit {
            kind,
            off,
            addr: base + off as usize,
            idle,
            aim,
            pointer: false,
        }
    }

    #[test]
    fn bytes_side_by_side_in_one_group_of_four_are_a_field() {
        let mut hits = alloc::vec![
            hit(70, 0x1000, 0x19, 0, 1),
            hit(70, 0x1000, 0x1a, 0, 2),
            hit(70, 0x1000, 0x1b, 0, 3),
            // The next group of four starts here.
            hit(70, 0x1000, 0x1c, 0, 4),
            hit(70, 0x1000, 0x1e, 5, 6),
        ];
        hits[3].pointer = true;
        let f = fields(&hits);
        assert_eq!(f.len(), 3);
        assert_eq!(
            (f[0].off, f[0].len, f[0].aim, f[0].pointer),
            (0x19, 3, [1, 2, 3, 0], false)
        );
        assert_eq!(
            (f[1].off, f[1].len, f[1].aim, f[1].pointer),
            (0x1c, 1, [4, 0, 0, 0], true)
        );
        assert_eq!(
            (f[2].off, f[2].len, f[2].idle, f[2].aim),
            (0x1e, 1, [5, 0, 0, 0], [6, 0, 0, 0])
        );
        assert_eq!(f[2].name(), "k70+0x1e");
        assert_eq!(f[2].base(), 0x1000);
    }

    fn some_fields() -> Vec<Field> {
        let mut hits = alloc::vec![
            hit(44, 0x1000, 0x10, 0, 1),
            hit(44, 0x1000, 0x20, 0, 1),
            hit(51, 0x3000, 0x1e0, 0, 2),
            hit(70, 0x5000, 0x19, 0, 1),
            hit(70, 0x5000, 0x124, 1, 5),
            hit(70, 0x5000, 0x200, 1, 5),
            hit(9, 0x7000, 0x8, 3, 4),
        ];
        hits[5].pointer = true;
        fields(&hits)
    }

    fn names(tests: &[Test]) -> Vec<&str> {
        tests.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn the_plan_goes_from_the_plain_kinds_to_the_risky_ones() {
        let f = some_fields();
        let p = plan(&f, &Options::parse(None, None, Some("no")));
        assert_eq!(
            names(&p),
            [
                "nothing",
                "k70",
                "k70+0x19",
                "k70+0x124",
                "k51+0x1e0",
                "k9+0x8",
                "safe",
                "k44",
                "k44+0x10",
                "k44+0x20",
                "all"
            ]
        );
        // The pointer is in no test.
        assert_eq!(p[1].fields.len(), 2);
        assert_eq!(p[6].fields.len(), 4);
        assert_eq!(p[10].fields.len(), 6);
        assert_eq!(p[2].what, "00 -> 01");
        assert!(p.iter().all(|t| !t.aim));
        // Both rounds: the plain kinds without and with the aim, then the risky ones.
        let p = plan(&f, &Options::parse(None, None, None));
        assert_eq!(p.len(), 22);
        assert_eq!(names(&p)[6..9], ["safe", "nothing aim", "k70 aim"]);
        assert!(p[7].aim && p[13].aim && !p[14].aim);
        assert_eq!(names(&p)[13..15], ["safe aim", "k44"]);
        assert_eq!(p[21].name, "all aim");
    }

    #[test]
    fn skipped_names_leave_fields_out_of_everything_and_groups_out_alone() {
        let f = some_fields();
        let p = plan(
            &f,
            &Options::parse(None, Some(" K70+0x124, k44 ,all aim"), None),
        );
        assert!(!names(&p).contains(&"k70+0x124"));
        assert!(!names(&p).contains(&"k70+0x124 aim"));
        // k70 is left with one field: no test of the group.
        assert!(!names(&p).contains(&"k70"));
        assert!(!names(&p).contains(&"k44") && !names(&p).contains(&"k44 aim"));
        assert!(
            names(&p).contains(&"k44+0x10")
                && names(&p).contains(&"all")
                && !names(&p).contains(&"all aim")
        );
        assert_eq!(p.iter().find(|t| t.name == "all").unwrap().fields.len(), 5);
    }

    /// A game in which the ped walks to a side with its body turned, unless byte `switch` holds
    /// `on`; `fights` is a byte the game writes back to zero on every call.
    struct Fake {
        mem: Vec<u8>,
        base: usize,
        switch: usize,
        on: u8,
        fights: Option<usize>,
        left: Option<bool>,
        aim: bool,
        front: bool,
        ped: usize,
        keys: Vec<(bool, bool)>,
        aims: u32,
    }

    impl Io for Fake {
        fn in_front(&self) -> bool {
            self.front
        }
        fn ped(&self) -> usize {
            self.ped
        }
        fn bases(&self) -> Option<Vec<(u16, usize)>> {
            Some(alloc::vec![(70, self.base), (51, self.base + 0x100)])
        }
        fn key(&mut self, left: bool, down: bool) -> bool {
            self.keys.push((left, down));
            self.left = down.then_some(left);
            true
        }
        fn aim(&mut self, down: bool) -> bool {
            self.aim = down;
            self.aims += down as u32;
            true
        }
        fn read(&self, addr: usize, out: &mut [u8]) {
            out.copy_from_slice(&self.mem[addr - self.base..addr - self.base + out.len()]);
        }
        fn write(&mut self, addr: usize, bytes: &[u8]) {
            self.mem[addr - self.base..addr - self.base + bytes.len()].copy_from_slice(bytes);
        }
        fn sample(&mut self) -> Option<Sample> {
            let Some(left) = self.left else {
                return Some(Sample {
                    speed: 0.0,
                    body: 0.0,
                    to: None,
                });
            };
            let side = if left { 90.0 } else { -90.0 };
            Some(if self.mem[self.switch] == self.on {
                Sample {
                    speed: 1.35,
                    body: 2.0,
                    to: Some(side),
                }
            } else {
                Sample {
                    speed: 1.9,
                    body: side,
                    to: Some(0.0),
                }
            })
        }
    }

    fn fake() -> (Fake, Vec<Field>) {
        let base = 0x10_0000;
        let io = Fake {
            mem: alloc::vec![0; 0x200],
            base,
            switch: 0x2d,
            on: 1,
            fights: Some(0x19),
            left: None,
            aim: false,
            front: true,
            ped: 7,
            keys: Vec::new(),
            aims: 0,
        };
        let f = fields(&[
            hit(70, base, 0x19, 0, 1),
            hit(70, base, 0x2d, 0, 1),
            hit(51, base + 0x100, 0xe0, 0, 2),
        ]);
        (io, f)
    }

    /// Runs the sweep with a call every 5 ms. The lines it logged.
    fn sweep(io: &mut Fake, run: &mut Run, stop_at: Option<u64>) -> Vec<String> {
        let mut lines = Vec::new();
        let mut now = 0;
        while !run.finished && now < 600_000_000 {
            now += 5_000;
            if let Some(f) = io.fights {
                io.mem[f] = 0;
            }
            if stop_at == Some(now) {
                io.front = false;
            }
            run.step(now, io);
            lines.append(&mut run.lines);
        }
        assert!(run.finished);
        lines
    }

    #[test]
    fn the_sweep_finds_the_switch_and_leaves_the_bytes_as_they_were() {
        let (mut io, f) = fake();
        io.mem[0x1e0] = 9;
        let tests = plan(&f, &Options::parse(None, None, None));
        assert_eq!(
            names(&tests)[..6],
            ["nothing", "k70", "k70+0x19", "k70+0x2d", "k51+0xe0", "safe"]
        );
        let mut run = Run::new(7, f, tests, 0);
        let lines = sweep(&mut io, &mut run, None);
        let of = |name: &str| {
            lines
                .iter()
                .filter(|l| l.contains(&alloc::format!(" {name}: ")))
                .cloned()
                .collect::<Vec<String>>()
        };
        // Each test: a line before it writes and one after.
        assert_eq!(of("nothing").len(), 2);
        assert!(
            of("nothing")[1].contains("body 90 -> 90 deg") && !of("nothing")[1].contains("HIT"),
            "{:?}",
            of("nothing")
        );
        assert!(
            of("k70")[1].ends_with("(1 of 2 fields) HIT"),
            "{:?}",
            of("k70")
        );
        assert!(
            of("k70+0x19")[1].contains("(1 of 1 fields)") && !of("k70+0x19")[1].contains("HIT")
        );
        assert!(of("k70+0x2d")[0].ends_with("k70+0x2d: 00 -> 01"));
        assert!(
            of("k70+0x2d")[1].contains(
                "body 90 -> 2 deg from the view, speed 1.90 -> 1.35, moving 0 -> -90 from the body"
            ),
            "{:?}",
            of("k70+0x2d")
        );
        assert!(of("k70+0x2d")[1].ends_with("0 found a value changed back (0 of 1 fields) HIT"));
        assert!(!of("k51+0xe0")[1].contains("HIT"));
        assert!(of("safe")[1].ends_with("HIT") && of("safe aim")[1].ends_with("HIT"));
        assert_eq!(
            lines[lines.len() - 2],
            "vr force: 12 tests done; hits: k70, k70+0x2d, safe, k70 aim, k70+0x2d aim, safe aim"
        );
        assert_eq!(lines[lines.len() - 1], "vr force: end");
        // The bytes are back (the one the game fights is the game's), the keys up, the sides in turns.
        assert_eq!((io.mem[0x2d], io.mem[0x1e0], io.mem[0x19]), (0, 9, 0));
        assert_eq!(io.left, None);
        assert!(!io.aim);
        assert_eq!(io.aims, 6);
        assert_eq!(
            io.keys[..4],
            [(true, true), (true, false), (false, true), (false, false)]
        );
        assert_eq!(io.keys.len(), 24);
    }

    #[test]
    fn a_window_that_goes_to_the_back_ends_the_sweep_with_the_bytes_put_back() {
        let (mut io, f) = fake();
        io.fights = None;
        let tests = plan(&f, &Options::parse(Some("k70 aim"), None, Some("yes")));
        // `force_from` is applied by `start`; here the round with the aim from its first test.
        assert_eq!(tests[1].name, "k70 aim");
        let mut run = Run::new(7, f, tests[1..].to_vec(), 0);
        // 0.4 s pause, 0.8 s walking, then the writing: stop in the middle of it.
        let lines = sweep(&mut io, &mut run, Some(1_500_000));
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "vr force: #0 k70 aim: 2 fields");
        assert_eq!(
            lines[1],
            "vr force: stopped at #0 of 5: the game's window is not in front; hits: none"
        );
        assert_eq!((io.mem[0x19], io.mem[0x2d]), (0, 0));
        assert_eq!(io.left, None);
        assert!(!io.aim);
    }

    #[test]
    fn components_that_moved_end_the_sweep_before_anything_is_written() {
        let (mut io, mut f) = fake();
        // The field's component is not where the game says kind 51 is.
        f[2].addr += 0x40;
        let tests = plan(&f, &Options::parse(Some(""), None, Some("no")));
        let at = tests.iter().position(|t| t.name == "k51+0xe0").unwrap();
        let mut run = Run::new(7, f, tests[at..].to_vec(), 0);
        let lines = sweep(&mut io, &mut run, None);
        assert_eq!(
            lines[0],
            "vr force: stopped at #0 of 2: the ped's components moved; hits: none"
        );
        assert!(io.keys.is_empty());
        assert!(io.mem.iter().all(|b| *b == 0));
    }

    #[test]
    fn the_input_is_the_size_windows_expects() {
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(core::mem::size_of::<Input>(), 40);
            assert_eq!(core::mem::offset_of!(Input, key), 8);
            assert_eq!(core::mem::offset_of!(KeyboardInput, extra), 16);
        }
    }

    #[test]
    fn options_read_the_settings() {
        let o = Options::parse(
            Some(" \"K44+0x1A0 aim\" "),
            Some("k70+0x124,, K44 "),
            Some("Si"),
        );
        assert_eq!(o.from, "k44+0x1a0 aim");
        assert_eq!(o.skip, ["k70+0x124", "k44"]);
        assert_eq!(o.rounds, Rounds::Aim);
        let o = Options::parse(None, None, None);
        assert!(o.from.is_empty() && o.skip.is_empty());
        assert_eq!(o.rounds, Rounds::Both);
    }
}

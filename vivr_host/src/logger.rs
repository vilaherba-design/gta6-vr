//! The log file and the folder the host keeps its files in.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

struct Log {
    file: Option<File>,
    start: Instant,
    lines: u32,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
static DIR: OnceLock<PathBuf> = OnceLock::new();
static EXE: OnceLock<String> = OnceLock::new();

/// No run writes more lines than this (a failure repeating every frame must not fill the disk).
const MAX_LINES: u32 = 20_000;

fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    // SAFETY: a buffer of the length given.
    let n = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// The folder for the log and the settings: `mods\` beside the program that runs the game (the
/// game folder, where VIper keeps its own logs) when there is one, else the folder of this DLL;
/// but the folder of this DLL first when `vivr_host.toml` is there.
pub(crate) fn dir() -> &'static Path {
    DIR.get().map(PathBuf::as_path).unwrap_or(Path::new("."))
}

pub(crate) fn exe_name() -> &'static str {
    EXE.get().map(String::as_str).unwrap_or("?")
}

pub(crate) fn init(own: HMODULE) {
    let exe = module_path(HMODULE::default());
    let _ = EXE.set(
        exe.as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let beside_game = exe
        .as_ref()
        .and_then(|p| p.parent())
        .map(|d| d.join("mods"))
        .filter(|d| d.is_dir());
    let beside_dll = module_path(own).and_then(|p| p.parent().map(Path::to_path_buf));
    // (0.5.24) A folder of its own (our launcher's `mods-vr`): the settings beside this DLL win.
    let own_folder = beside_dll
        .clone()
        .filter(|d| d.join("vivr_host.toml").is_file());
    let dir = own_folder
        .or(beside_game)
        .or(beside_dll)
        .unwrap_or_else(|| PathBuf::from("."));
    let file = File::create(dir.join("vivr_host.log")).ok();
    let _ = DIR.set(dir);
    let _ = LOG.set(Mutex::new(Log {
        file,
        start: Instant::now(),
        lines: 0,
    }));
}

pub(crate) fn write(args: std::fmt::Arguments<'_>) {
    let Some(log) = LOG.get() else { return };
    let Ok(mut log) = log.lock() else { return };
    if log.lines >= MAX_LINES {
        return;
    }
    log.lines += 1;
    let t = log.start.elapsed().as_secs_f64();
    let last = log.lines == MAX_LINES;
    if let Some(f) = log.file.as_mut() {
        let _ = writeln!(f, "[{t:10.3}] {args}");
        if last {
            let _ = writeln!(
                f,
                "[{t:10.3}] (log full: nothing more is written in this run)"
            );
        }
        let _ = f.flush();
    }
}

/// The wall clock of the PC (local time) as `HH:MM:SS.mmm`, for lines a person matches with
/// what they saw (0.5.11).
pub(crate) fn clock() -> String {
    // SAFETY: no arguments; it fills and returns a plain struct.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::logger::write(format_args!($($arg)*))
    };
}

//! The PC as the launcher reads it: the graphics card the layer runs on and its memory, an NVIDIA
//! card anywhere in it, the screen and its refresh rate, the RAM and the page files; the
//! suggestion of options for it, and the warning when Windows cannot give a run enough memory.

use crate::paths::{Layer, wide};
use crate::texts::{Lang, fmt, text};

/// The sizes `clancy.exe` takes (`clancy-game`'s resolution option): 16:9, then wide and 16:10.
pub const RES_SIZES: [&str; 12] =
    ["3840x2160", "2560x1440", "1920x1080", "1664x936", "1600x900", "1280x720", "5120x2160", "3840x1600", "3440x1440", "2560x1080", "5120x1440", "3840x1080"];

#[derive(Clone, Debug)]
pub struct Hardware {
    pub gpu: String,
    pub vram_gb: f64,
    pub screen_w: u32,
    pub screen_h: u32,
    pub hz: u32,
    pub ram_gb: f64,
    /// The card's driver as the registry has it: its version and its date (year, month, day).
    pub driver: Option<Driver>,
    /// Resizable BAR as `clancy.exe adapter` finds it (the card's memory the processor maps),
    /// or `None` where it did not say (an older `clancy.exe`, no card).
    pub rebar: Option<bool>,
    /// The card's own BAR large (on in the BIOS), as Vulkan says it (1.7.5): it can be on while
    /// this Windows gives the layer no way to map it. `None`: unknown.
    pub bar: Option<bool>,
    /// The card has no Resizable BAR at all (an NVIDIA card before the RTX 30, 1.7.6): no BIOS
    /// setting turns it on.
    pub bar_none: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Driver {
    pub version: String,
    pub date: (u32, u32, u32),
    /// The maker's driver page.
    pub page: &'static str,
}

/// A driver older than this many days is called out of date: the game is recent, and its
/// players' crash reports with old drivers (device removals, black textures) go away with a
/// current one.
pub const DRIVER_OLD_DAYS: i64 = 180;

/// `DriverDate` as the registry writes it (`M-D-YYYY`).
fn driver_date(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.trim().split('-').map(|p| p.parse::<u32>().ok());
    let (m, d, y) = (parts.next()??, parts.next()??, parts.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d) && y >= 2000).then_some((y, m, d))
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_of(y: u32, m: u32, d: u32) -> i64 {
    let (y, m, d) = (i64::from(y) - i64::from(m <= 2), i64::from(m), i64::from(d));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

impl Driver {
    /// The driver's age in days today.
    pub fn age_days(&self) -> i64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86_400);
        now - days_of(self.date.0, self.date.1, self.date.2)
    }

    /// The date as month/year.
    pub fn month_year(&self) -> String {
        format!("{:02}/{}", self.date.1, self.date.0)
    }
}

/// The driver of the display adapter named `gpu` (else of the one with the most memory).
fn driver_of(gpu: &str) -> Option<Driver> {
    let want = gpu.to_ascii_uppercase();
    let keys: Vec<String> = (0..32).map(|i| format!(r"{DISPLAY_CLASS}\{i:04}")).filter(|k| reg_text(k, "DriverDesc").is_some()).collect();
    let mem = |k: &String| reg_u64(k, "HardwareInformation.qwMemorySize").or_else(|| reg_u64(k, "HardwareInformation.MemorySize")).unwrap_or(0);
    let key = keys
        .iter()
        .find(|k| reg_text(k, "DriverDesc").is_some_and(|n| !want.is_empty() && n.to_ascii_uppercase() == want))
        .or_else(|| keys.iter().max_by_key(|k| mem(k)))?;
    let name = format!("{} {}", reg_text(key, "DriverDesc").unwrap_or_default(), reg_text(key, "ProviderName").unwrap_or_default()).to_ascii_uppercase();
    let page = if name.contains("NVIDIA") {
        "https://www.nvidia.com/Download/index.aspx"
    } else if name.contains("AMD") || name.contains("RADEON") || name.contains("ADVANCED MICRO") {
        "https://www.amd.com/en/support/download/drivers.html"
    } else if name.contains("INTEL") {
        "https://www.intel.com/content/www/us/en/download/785597/intel-arc-iris-xe-graphics-windows.html"
    } else {
        return None;
    };
    Some(Driver { version: reg_text(key, "DriverVersion").unwrap_or_default(), date: driver_date(&reg_text(key, "DriverDate")?)?, page })
}

/// A registry value's text, or `None`.
fn reg_text(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let (k, n) = (wide(key), wide(name));
    let mut buf = vec![0u16; 8192];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: terminated names; a buffer of `size` bytes.
    let ok = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    } == 0;
    ok.then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn reg_u64(key: &str, name: &str) -> Option<u64> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW};
    let (k, n) = (wide(key), wide(name));
    let mut buf = [0u8; 8];
    let mut size = 8u32;
    // SAFETY: terminated names; eight bytes.
    let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), n.as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) } == 0;
    ok.then(|| match size {
        4 => u64::from(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]])),
        8 => u64::from_le_bytes(buf),
        _ => 0,
    })
}

const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// The display adapters the registry lists: (name, provider, memory bytes).
fn adapters() -> Vec<(String, String, u64)> {
    (0..32)
        .filter_map(|i| {
            let key = format!(r"{DISPLAY_CLASS}\{i:04}");
            let name = reg_text(&key, "DriverDesc")?;
            let provider = reg_text(&key, "ProviderName").unwrap_or_default();
            let mem = reg_u64(&key, "HardwareInformation.qwMemorySize").or_else(|| reg_u64(&key, "HardwareInformation.MemorySize")).unwrap_or(0);
            Some((name, provider, mem))
        })
        .collect()
}

/// An NVIDIA card in this PC (`CLANCY_LAUNCHER_NVIDIA=1` says yes, for testing).
pub fn has_nvidia() -> bool {
    std::env::var("CLANCY_LAUNCHER_NVIDIA").is_ok_and(|v| v.trim() == "1")
        || adapters().iter().any(|(n, p, _)| n.to_ascii_uppercase().contains("NVIDIA") || p.to_ascii_uppercase().contains("NVIDIA"))
}

/// Whether Intel's multi-frame generation (XeSS 3x and 4x) can run here: Intel offers it on its
/// own cards only (an AMD or NVIDIA card gets 2x from the same library). An Intel Arc card, or
/// only Intel graphics (a Core Ultra's); an Intel chip's graphics beside another maker's card do
/// not count, the game runs on the other card.
pub fn has_intel_mfg() -> bool {
    let list = adapters();
    let intel = |n: &str, p: &str| n.to_ascii_uppercase().contains("INTEL") || p.to_ascii_uppercase().contains("INTEL");
    list.iter().any(|(n, _, _)| n.to_ascii_uppercase().contains("ARC"))
        || (!list.is_empty() && list.iter().all(|(n, p, _)| intel(n, p)))
}

/// The RAM in bytes, and the commit limit (RAM and page files) in bytes.
pub fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized structure.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (0, 0);
    }
    (m.ullTotalPhys, m.ullTotalPageFile)
}

/// The primary screen's size in pixels and its refresh rate.
fn screen() -> (u32, u32, u32) {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: the primary display's current mode, a sized structure.
    if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) } == 0 {
        return (1920, 1080, 60);
    }
    (mode.dmPelsWidth.max(1), mode.dmPelsHeight.max(1), if mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 60 })
}

/// The series of an RTX card by its name (`RTX 4070` 4, `RTX 5080 Laptop GPU` 5), or `None`.
pub fn rtx_series(gpu: &str) -> Option<u32> {
    let g = gpu.to_ascii_uppercase();
    g.split("RTX").skip(1).find_map(|rest| {
        let digits: String = rest.trim_start().chars().take_while(char::is_ascii_digit).collect();
        (digits.len() == 4).then(|| digits[..1].parse().ok()).flatten()
    })
}

/// The size of the monitor the game is shown on (`monitor`: `primary` or a device name, as
/// [`displays`] lists them) as an output size the game takes (`<w>x<h>`, even sides, from
/// 1280x720 to 7680x4320: the layer's own bounds), or `None`: the launcher's "the monitor's own".
pub fn monitor_resolution(monitor: &str) -> Option<String> {
    let (w, h) = displays()
        .into_iter()
        .find(|d| if monitor == "primary" { d.primary } else { d.device.eq_ignore_ascii_case(monitor) })
        .map_or_else(|| { let (w, h, _) = screen(); (w, h) }, |d| (d.width, d.height));
    fits_output(w, h).then(|| format!("{w}x{h}"))
}

/// A monitor of the desktop: Windows' device name (`\\.\DISPLAY2`, what `CLANCY_MONITOR` takes),
/// the monitor's own name, its current mode, and whether it is the primary.
#[derive(Clone, Debug)]
pub struct Display {
    pub device: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub primary: bool,
}

/// The monitors of the desktop, in Windows' order.
pub fn displays() -> Vec<Display> {
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW,
        ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
    };
    fn text(w: &[u16]) -> String {
        String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())]).trim().to_owned()
    }
    let mut out = Vec::new();
    for i in 0..16 {
        let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..unsafe { std::mem::zeroed() } };
        // SAFETY: the i-th display adapter output, a structure of the size it says.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
            break;
        }
        if dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
            continue;
        }
        let mut mon = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..unsafe { std::mem::zeroed() } };
        // SAFETY: the output's own (terminated) name, its first monitor.
        let named = unsafe { EnumDisplayDevicesW(dd.DeviceName.as_ptr(), 0, &mut mon, 0) } != 0;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        // SAFETY: the output's own (terminated) name, a sized mode structure.
        if unsafe { EnumDisplaySettingsW(dd.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } == 0 {
            continue;
        }
        out.push(Display {
            device: text(&dd.DeviceName),
            name: if named { text(&mon.DeviceString) } else { String::new() },
            width: mode.dmPelsWidth,
            height: mode.dmPelsHeight,
            hz: mode.dmDisplayFrequency,
            primary: dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0,
        });
    }
    out
}

/// Whether the layer takes `w` x `h` as an output size (`CLANCY_RESOLUTION`).
pub fn fits_output(w: u32, h: u32) -> bool {
    (1280..=7680).contains(&w) && (720..=4320).contains(&h) && w.is_multiple_of(2) && h.is_multiple_of(2)
}

/// `clancy.exe adapter`'s card: name, memory in GB, Resizable BAR in use, the card's own BAR,
/// and whether the card has none at all.
type AdapterLine = (String, f64, Option<bool>, Option<bool>, bool);

/// What `clancy.exe adapter` says: the card the layer runs on (`name\tMiB\t0xVVVV`).
fn layer_adapter(layer: &Layer) -> Option<AdapterLine> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(&layer.exe).arg("adapter").creation_flags(0x0800_0000).output().ok()?;
    adapter_line(&String::from_utf8_lossy(&out.stdout))
}

/// `clancy.exe adapter`'s line (`name\tMiB\t0xVVVV[\trebar=on|off[\tbar=on|off|none|unknown]]`):
/// the card, its memory in GB, Resizable BAR in use where the line says it (1.7.4 and later),
/// the card's own BAR (1.7.5), and whether the card has none at all (`none`, 1.7.6: off).
fn adapter_line(text: &str) -> Option<AdapterLine> {
    let line = text.lines().rev().find(|l| l.contains('\t'))?;
    let mut parts = line.split('\t');
    let name = parts.next()?.trim().to_owned();
    let mib = parts.next()?.trim().parse::<f64>().ok()?;
    let rest: Vec<&str> = parts.skip(1).map(str::trim).collect();
    let rebar = rest.iter().find_map(|p| p.strip_prefix("rebar=")).map(|v| v == "on");
    let said = rest.iter().find_map(|p| p.strip_prefix("bar="));
    let bar = said.and_then(|v| match v {
        "on" => Some(true),
        "off" | "none" => Some(false),
        _ => None,
    });
    Some((name, mib / 1024.0, rebar, bar, said == Some("none")))
}

pub fn hardware(layer: Option<&Layer>) -> Hardware {
    let (mut gpu, mut vram_gb, rebar, bar, bar_none) =
        layer.and_then(layer_adapter).unwrap_or_else(|| ("?".to_owned(), 0.0, None, None, false));
    if vram_gb <= 0.0
        && let Some((name, _, mem)) = adapters().into_iter().max_by_key(|a| a.2)
        && mem > 0
    {
        gpu = name;
        vram_gb = mem as f64 / f64::from(1u32 << 30);
    }
    let (w, h, hz) = screen();
    let (ram, _) = memory();
    let driver = driver_of(&gpu);
    Hardware { gpu, vram_gb, screen_w: w, screen_h: h, hz, ram_gb: ram as f64 / f64::from(1u32 << 30), driver, rebar, bar, bar_none }
}

/// The version of [`recommendation`]: a launcher that finds an older one in its settings
/// (`reco_version`) offers the suggestion once again. 2 (1.6.4): the console, the streaming
/// budget back to automatic, frame generation off and two levels down of texture detail on
/// 6 GB cards, texture upgrades a frame on large cards. 3 (1.7.1): native upscaling (DLAA,
/// FSR's anti-aliasing alone) suggested only up to 1080p: it had been on every card of 12 GB
/// and more up to 1440p, where the card bound the frame (2560x1440 on an RX 7800 XT: 30 fps,
/// the card 98 % busy), so players took the layer for slow; a part of the output below 1440p
/// no smaller than ultra quality's, to stay sharp.
pub const RECO_VERSION: &str = "3";

/// The suggestion for `hw`: resolution, upscaler, frame rate, texture detail, console,
/// streaming budget, texture upgrades a frame and, on cards under 9 GB, frame generation.
///
/// From players' reports (1.5-1.6, and larp's): on 6 and 8 GB cards textures load late or
/// blurry and the title stops at a starved streaming pool (+0x2279daa) unless its memory is
/// spared: textures one (8 GB) or two (6 GB) levels down, frame generation off (its targets
/// take the card's memory), and the title as Series S, whose own streaming budget (3977 MB)
/// is the smaller (Series X: 6236 MB). The streaming budget itself is best automatic, sized
/// by the card since 1.6.4 (`clancy_gpu` `pager`): a value pinned in the launcher stays the
/// same on every card. On cards of 12 GB and more the budget is not what holds textures
/// back: the title upgrades at most 5 a frame, and more fill a new scene sooner.
pub fn recommendation(hw: &Hardware) -> Vec<(&'static str, String)> {
    let screen = format!("{}x{}", hw.screen_w, hw.screen_h);
    let sizes: Vec<(&str, u32, u32)> = RES_SIZES
        .iter()
        .map(|s| {
            let (w, h) = s.split_once('x').unwrap_or(("0", "0"));
            (*s, w.parse().unwrap_or(0), h.parse().unwrap_or(0))
        })
        .collect();
    let res = if RES_SIZES.contains(&screen.as_str()) {
        screen
    } else if fits_output(hw.screen_w, hw.screen_h) {
        // A screen of a size not in the list (2560x1600, 5120x2160...): its own size.
        "monitor".to_owned()
    } else {
        let aspect = f64::from(hw.screen_w) / f64::from(hw.screen_h.max(1));
        let fit: Vec<_> = sizes.iter().filter(|s| s.1 <= hw.screen_w && s.2 <= hw.screen_h).collect();
        let largest = |want: f64| {
            fit.iter()
                .filter(|s| (f64::from(s.1) / f64::from(s.2) - want).abs() < 0.05)
                .max_by_key(|s| u64::from(s.1) * u64::from(s.2))
                .map(|s| s.0.to_owned())
        };
        largest(aspect).or_else(|| largest(16.0 / 9.0)).unwrap_or_else(|| "1280x720".to_owned())
    };
    // `monitor` (the screen's own size) has its height in the screen, not in its text.
    let h: u32 = if res == "monitor" { hw.screen_h } else { res.split_once('x').and_then(|(_, h)| h.parse().ok()).unwrap_or(1080) };
    let v = hw.vram_gb;
    // Native size (DLAA, FSR's anti-aliasing alone) only up to 1080p, where it is cheap and a
    // part of it would be blurred (quality at 1080p draws 720 lines, at 720p 480); from 1440p
    // up a part, the larger the output the smaller, never under about 720 lines drawn.
    let mut upscaler = match (h, v) {
        (..=720, v) if v >= 7.0 => "fsr native",
        (..=720, _) => "fsr ultra quality",
        (..=1080, v) if v >= 11.0 => "fsr native",
        (..=1080, v) if v >= 7.0 => "fsr ultra quality",
        (..=1080, _) => "fsr quality",
        (..=1440, v) if v >= 11.0 => "fsr quality",
        (..=1440, v) if v >= 7.0 => "fsr balanced",
        (..=1440, _) => "fsr performance",
        (_, v) if v >= 11.0 => "fsr balanced",
        _ => "fsr performance",
    }
    .to_owned();
    let g = hw.gpu.to_ascii_uppercase();
    if g.contains("NVIDIA") && g.contains("RTX") {
        upscaler = upscaler.replacen("fsr ", "dlss ", 1);
    }
    let rate = if hw.hz >= 59 {
        "60"
    } else if hw.hz >= 40 {
        "40"
    } else {
        "30"
    };
    let small = v > 0.0 && v < 9.0;
    let texture = if v > 0.0 && v < 7.0 {
        "2 levels down"
    } else if small {
        "1 level down"
    } else {
        "full"
    };
    let console = if small { "series-s" } else { "series-x" };
    let upgrades = if v >= 11.5 { "20" } else { "default" };
    let mut out = vec![
        ("resolution", res),
        ("upscaler", upscaler),
        ("frame_rate", rate.to_owned()),
        ("texture_detail", texture.to_owned()),
        ("console", console.to_owned()),
        ("stream_budget", "default".to_owned()),
        ("texture_upgrades", upgrades.to_owned()),
    ];
    if small {
        out.push(("frame_generation", "off".to_owned()));
    }
    out
}

/// A number as .NET's `N0` gives it in `lang`: rounded, thousands by `,` (English) or `.`.
pub fn n0(value: f64, lang: Lang) -> String {
    let sep = lang.thousands();
    crate::paths::thousands(value.max(0.0).round() as u64, sep)
}

fn free_and_total(drive: &str) -> Option<(f64, f64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = wide(&format!("{drive}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: a terminated root path; two outputs.
    let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) } != 0;
    ok.then(|| (free as f64 / f64::from(1u32 << 30), total as f64 / f64::from(1u32 << 30)))
}

/// Below this (RAM and page files, GB) PLAY does not start the game (1.7.3: the page file
/// required, the 40 GB a run needs; 32 GB until 1.7.2, a warning between).
pub const BLOCK_GB: f64 = 40.0;

/// The page file to set on a PC with `ram_gb` of RAM, as Windows' Custom size takes it (MB,
/// plain digits): its initial size what makes 40 GB with the RAM (at least 4 GB), its
/// maximum 8 GB more for room.
pub fn page_file_mb(ram_gb: f64) -> (u64, u64) {
    let initial = ((40.0 - ram_gb).ceil().max(4.0) as u64) * 1024;
    (initial, initial + 8 * 1024)
}

/// Whether a PC that can commit `reach_gb` (RAM and page files) is kept from PLAY.
pub fn blocks(reach_gb: f64) -> bool {
    reach_gb < BLOCK_GB
}

/// The warning when Windows can commit less than a run needs (RAM and page files, 40 GB), and
/// whether PLAY is refused ([`blocks`]), or `None`. A file of a fixed size counts at its maximum; one Windows manages grows only as far
/// as the drive's free space and Windows' own cap for it (three times the RAM, at least 4 GB, at
/// most an eighth of the drive). Mixed or unreadable: not judged.
pub fn memory_check(lang: Lang) -> Option<(String, bool)> {
    const NEED_GB: f64 = 40.0;
    let (ram, limit) = memory();
    if ram == 0 {
        return None;
    }
    let ram_gb = ram as f64 / f64::from(1u32 << 30);
    let files = reg_text(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management", "PagingFiles")?;
    let mut fixed_gb = 0.0;
    let mut managed: Vec<String> = Vec::new();
    for entry in files.split('\0') {
        let p: Vec<&str> = entry.split_whitespace().collect();
        let Some(first) = p.first() else { continue };
        let (min, max) = (p.get(1).and_then(|v| v.parse::<i64>().ok()), p.get(2).and_then(|v| v.parse::<i64>().ok()));
        let is_managed = first.starts_with('?') || p.len() < 3 || (min == Some(0) && max == Some(0));
        if is_managed {
            let drive = if first.starts_with('?') {
                std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned())
            } else {
                first.chars().take(2).collect()
            }
            .to_ascii_uppercase();
            if !managed.contains(&drive) {
                managed.push(drive);
            }
        } else {
            fixed_gb += max.unwrap_or(0) as f64 / 1024.0;
        }
    }
    let t = |k| text(lang, k);
    if !managed.is_empty() {
        if fixed_gb > 0.0 {
            return None;
        }
        let now_gb = (limit.saturating_sub(ram)) as f64 / f64::from(1u32 << 30);
        let (mut free, mut cap) = (0.0, 0.0);
        for d in &managed {
            let (f, total) = free_and_total(d)?;
            free += f;
            cap += (3.0 * ram_gb).max(4.0).min(total / 8.0);
        }
        let reach = ram_gb + (now_gb + free).min(cap);
        if reach >= NEED_GB {
            return None;
        }
        let by_disk = now_gb + free < cap && ram_gb + cap >= NEED_GB;
        let fix = if by_disk {
            fmt(t("m_memory_disk"), &[&n0((NEED_GB - reach).ceil(), lang), &managed.join(", ")])
        } else {
            {
                let (initial, max) = page_file_mb(ram_gb);
                fmt(t("m_memory_fixed"), &[&initial.to_string(), &max.to_string()])
            }
        };
        let now = fmt(t("m_memory_now"), &[&n0((now_gb + free).min(cap), lang)]);
        let block = blocks(reach);
        let template = t(if block { "m_memory_block" } else { "m_memory" });
        return Some((fmt(template, &[&n0(reach, lang), &n0(ram_gb, lang), &now, &fix]), block));
    }
    let reach = ram_gb + fixed_gb;
    if reach >= NEED_GB {
        return None;
    }
    let now = fmt(t("m_memory_now"), &[&n0(fixed_gb, lang)]);
    let (initial, max) = page_file_mb(ram_gb);
    let fix = fmt(t("m_memory_fixed"), &[&initial.to_string(), &max.to_string()]);
    let block = blocks(reach);
    let template = t(if block { "m_memory_block" } else { "m_memory" });
    Some((fmt(template, &[&n0(reach, lang), &n0(ram_gb, lang), &now, &fix]), block))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(gpu: &str, vram: f64, w: u32, h: u32, hz: u32) -> Hardware {
        Hardware { gpu: gpu.into(), vram_gb: vram, screen_w: w, screen_h: h, hz, ram_gb: 32.0, driver: None, rebar: None, bar: None, bar_none: false }
    }

    #[test]
    fn rtx_50_cards_are_known_by_name() {
        assert_eq!(rtx_series("NVIDIA GeForce RTX 5070 Ti"), Some(5));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 5090 Laptop GPU"), Some(5));
        assert_ne!(rtx_series("NVIDIA GeForce RTX 4090"), Some(5));
        assert_ne!(rtx_series("NVIDIA GeForce RTX 3060"), Some(5));
        assert_ne!(rtx_series("NVIDIA RTX A5000"), Some(5));
        assert_ne!(rtx_series("AMD Radeon RX 7800 XT"), Some(5));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 4070 SUPER"), Some(4));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 3060"), Some(3));
        assert_eq!(rtx_series("NVIDIA RTX A5000"), None);
    }

    #[test]
    fn play_is_kept_from_a_pc_under_40_gb_and_the_page_file_to_set() {
        assert!(blocks(24.0));
        assert!(blocks(39.9));
        assert!(!blocks(40.0));
        // 16 GB of RAM: 24 GB more, up to 32; 32 GB: 8 up to 16; 64 GB: the 4 GB least.
        assert_eq!(page_file_mb(16.0), (24576, 32768));
        assert_eq!(page_file_mb(31.9), (9216, 17408));
        assert_eq!(page_file_mb(64.0), (4096, 12288));
    }

    #[test]
    fn the_adapter_line_says_resizable_bar_where_it_can() {
        let (name, gb, rebar, bar, none) = adapter_line("D3D12 runtime: ...\nNVIDIA GeForce RTX 3060 Ti\t8192\t0x10de\trebar=off\n").unwrap();
        assert_eq!((name.as_str(), gb, rebar, bar, none), ("NVIDIA GeForce RTX 3060 Ti", 8.0, Some(false), None, false));
        // A card with none at all: off, and said so.
        let line = adapter_line("NVIDIA GeForce RTX 2060 SUPER\t8192\t0x10de\trebar=off\tbar=none").unwrap();
        assert_eq!((line.3, line.4), (Some(false), true));
        assert_eq!(adapter_line("AMD Radeon RX 7800 XT\t16368\t0x1002\trebar=on").unwrap().2, Some(true));
        // On in the BIOS, but no upload heaps on this Windows: in use no, the card's yes.
        let line = adapter_line("NVIDIA GeForce RTX 4070\t12282\t0x10de\trebar=off\tbar=on").unwrap();
        assert_eq!((line.2, line.3), (Some(false), Some(true)));
        assert_eq!(adapter_line("X\t8192\t0x1002\trebar=off\tbar=unknown").unwrap().3, None);
        // An older clancy.exe says nothing of it.
        assert_eq!(adapter_line("AMD Radeon RX 7800 XT\t16368\t0x1002").unwrap().2, None);
    }

    #[test]
    fn driver_dates_and_ages() {
        assert_eq!(driver_date("11-26-2025"), Some((2025, 11, 26)));
        assert_eq!(driver_date("2-3-2026 "), Some((2026, 2, 3)));
        assert_eq!(driver_date("13-1-2026"), None);
        assert_eq!(driver_date("x"), None);
        assert_eq!(days_of(1970, 1, 1), 0);
        assert_eq!(days_of(2000, 3, 1), 11_017);
        assert_eq!(days_of(2026, 12, 10) - days_of(2026, 6, 13), 180);
    }

    #[test]
    fn the_suggestion_follows_the_card_and_the_screen() {
        let r = recommendation(&hw("AMD Radeon RX 7800 XT", 16.0, 2560, 1440, 165));
        assert_eq!(r.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["2560x1440", "fsr quality", "60", "full", "series-x", "default", "20"]);
        let r = recommendation(&hw("NVIDIA GeForce RTX 4060", 8.0, 1920, 1080, 60));
        assert_eq!(r.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["1920x1080", "dlss ultra quality", "60", "1 level down", "series-s", "default", "default", "off"]);
        // Native only up to 1080p: DLAA at 1080p on 12 GB, DLSS quality at 1440p, balanced at 4K.
        let up = |g: &str, v: f64, w: u32, h: u32| recommendation(&hw(g, v, w, h, 60))[1].1.clone();
        assert_eq!(up("NVIDIA GeForce RTX 3060", 12.0, 1920, 1080), "dlss native");
        assert_eq!(up("NVIDIA GeForce RTX 4070 SUPER", 12.0, 2560, 1440), "dlss quality");
        assert_eq!(up("NVIDIA GeForce RTX 4090", 24.0, 3840, 2160), "dlss balanced");
        assert_eq!(up("AMD Radeon RX 6600", 8.0, 1280, 720), "fsr native");
        // A 2560x1600 screen gets its own size, and the upscaler of a 1600-line output.
        let r = recommendation(&hw("NVIDIA GeForce RTX 4080", 16.0, 2560, 1600, 60));
        assert_eq!((r[0].1.as_str(), r[1].1.as_str()), ("monitor", "dlss balanced"));
        // 1366x768 is in no list: its own size (1.7.2), a 768-line output.
        let r = recommendation(&hw("Intel Arc", 6.0, 1366, 768, 50));
        assert_eq!(r.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["monitor", "fsr quality", "40", "2 levels down", "series-s", "default", "default", "off"]);
        // 2560x1600 (16:10): in no list, the monitor's own size (1.7.2), a 1600-line output.
        let r = recommendation(&hw("AMD", 12.0, 2560, 1600, 60));
        assert_eq!(r[0].1, "monitor");
        assert_eq!(r[1].1, "fsr balanced");
        // 12 GB: Series X, the card's own texture detail, more texture upgrades, frame
        // generation left as chosen.
        assert_eq!(r.iter().map(|x| x.1.as_str()).skip(3).collect::<Vec<_>>(), ["full", "series-x", "default", "20"]);
    }

    #[test]
    fn numbers_as_n0() {
        assert_eq!(n0(31.6, Lang::En), "32");
        assert_eq!(n0(12288.0, Lang::En), "12,288");
        assert_eq!(n0(12288.0, Lang::Pt), "12.288");
    }
}

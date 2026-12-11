//! OptiScaler for frame generation on NVIDIA cards that DLSS frame generation does not run on
//! (RTX 20 and 30), installed from the Mods page (docs/frame-generation.md, section 2): `clancy.exe`
//! gives DLSS frame generation's inputs to NVIDIA Streamline, OptiScaler answers in DLSS-G's place
//! and makes the frames with Intel's XeFG. `clancy.exe` finds it by its version resource and picks
//! the Streamline backend for it by itself (`apps/clancy/src/fgtools.rs`).
//!
//! - OptiScaler 0.9.5, from its own GitHub release (GPL-3.0; a 7z archive, read here by
//!   `sevenz-rust2`, so that Windows 10's `tar`, which has no 7z, is not needed), checked against
//!   its size and SHA-256: `OptiScaler.dll` as `bin\dxgi.dll`, `OptiScaler.ini` with the lines of
//!   the guide changed, Intel's `libxess_fg.dll` and `libxell.dll` (signed by Intel), and their
//!   licences in `bin\optiscaler-licenses`. Clancy's zip carries none of them.
//! - MFG Unlocker 1.7.3 (MIT), when asked: its `MFGUnlocker.dll` as `bin\winmm.dll`, for XeFG's
//!   multi-frame generation on other cards than Intel's.
//! - What was installed, each file with its SHA-256, is kept in `bin\optiscaler-installed.txt`:
//!   turning it off removes those files where they are unchanged, nothing else. A file of the set
//!   that the launcher did not put there (another OptiScaler, another mod's `dxgi.dll`) is never
//!   written over: nothing is installed then.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::update::Progress;

pub const VERSION: &str = "0.9.5";
pub const PAGE: &str = "https://github.com/optiscaler/OptiScaler/releases/tag/v0.9.5";
const URL: &str = "https://github.com/optiscaler/OptiScaler/releases/download/v0.9.5/Optiscaler_0.9.5-final.20261116.7z";
/// The archive's size and SHA-256, as the release lists them.
pub const SIZE: u64 = 70_418_897;
const SHA: &str = "77E3ED76BED04E1FB32BACB5A72799FF172F3DA22ED5231C0CF3E84FE6761662";

/// A file taken from a download: its name there, its name in `bin`, its SHA-256 and who signs it.
struct Member {
    from: &'static str,
    to: &'static str,
    sha: &'static str,
    signer: Option<&'static str>,
}

/// The folder of the licences, in `bin`.
pub const LICENSE_DIR: &str = "optiscaler-licenses";
const MANIFEST: &str = "optiscaler-installed.txt";

/// What frame generation through OptiScaler takes from its archive (the guide's list; its
/// upscalers, FSR, Vulkan, fakenvapi and Agility SDK files are not needed for it).
const MEMBERS: [Member; 4] = [
    Member { from: "OptiScaler.dll", to: "dxgi.dll", sha: "E2300905B2B7E6E14C8C4B02C0C555C4582FAFC92A2E36E117CE027B7E259D59", signer: None },
    Member { from: "libxess_fg.dll", to: "libxess_fg.dll", sha: "EC5E0C65E075570C6EDE72618BB666D0BE0C2E10B2EA9762C0FE8CB8E375AB27", signer: Some("Intel Corporation") },
    Member { from: "libxell.dll", to: "libxell.dll", sha: "D2030DCD694FDA8F2EC7E044B13E6DB8F0B56D4BA9113A5EFAD334E3F3DED8C7", signer: Some("Intel Corporation") },
    Member { from: "Licenses/XeSS_LICENSE.txt", to: r"optiscaler-licenses\XeSS_LICENSE.txt", sha: "784BE42C39A4A4D03CF85D88E15E59D75828FCA773CE45B8DBFFFBD7EAF208DF", signer: None },
];
/// `OptiScaler.ini` as the archive has it, before [`INI_KEYS`].
const INI_FROM: &str = "OptiScaler.ini";
const INI_SHA: &str = "4F3314DC1FC4ECAD800B2CE99C2ADF972EDA3954504DC3A273487DDAAB75924D";
/// The lines of `OptiScaler.ini` the guide changes (section, key, value); the rest stays as shipped.
pub const INI_KEYS: [(&str, &str, &str); 5] = [
    ("Upscalers", "Dx12Upscaler", "dlss"),
    ("FrameGen", "Enabled", "true"),
    ("FrameGen", "FGInput", "dlssg"),
    ("FrameGen", "FGOutput", "xefg"),
    ("XeFG", "InterpolationCount", "1"),
];
/// What is said of OptiScaler beside its files.
const NOTICE_NAME: &str = r"optiscaler-licenses\OptiScaler.txt";

pub const UNLOCKER_VERSION: &str = "1.7.3";
pub const UNLOCKER_PAGE: &str = "https://github.com/dashdogy/MFG-Unlocker/releases/tag/v1.7.3";
const UNLOCKER_URL: &str = "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip";
pub const UNLOCKER_SIZE: u64 = 5_365_303;
const UNLOCKER_SHA: &str = "004A22747FD00AA0EA906B5D9A6F2F7EF35578631B7F3849DA73CBA811CD1222";
const UNLOCKER_DLL: Member = Member { from: "MFGUnlocker.dll", to: "winmm.dll", sha: "AE31D1D40AD47C017E7A61C94B40EE828475EBC544BF4A84711C70B7FA46DB7C", signer: None };
/// MFG Unlocker's licence and notice, from its repository at the release's tag.
const UNLOCKER_TEXTS: [(&str, &str, &str); 2] = [
    ("https://raw.githubusercontent.com/dashdogy/MFG-Unlocker/v1.7.3/LICENSE", r"optiscaler-licenses\MFG-Unlocker-LICENSE.txt", "433DA96087FD9B91AFD44C6350CA92DA53167C9636A0A71E428F71036D8C372F"),
    ("https://raw.githubusercontent.com/dashdogy/MFG-Unlocker/v1.7.3/NOTICE.md", r"optiscaler-licenses\MFG-Unlocker-NOTICE.md", "5E62FD8B80E448996C61DB08E8CFAA623B2152C39172056FEDE57556ECB6EC8F"),
];

/// The files in `bin` that are OptiScaler's here; one of them there and not the launcher's blocks
/// the install.
pub const OPTISCALER_FILES: [&str; 4] = ["dxgi.dll", "OptiScaler.ini", "libxess_fg.dll", "libxell.dll"];
pub const UNLOCKER_FILES: [&str; 1] = ["winmm.dll"];

/// What is installed (or removed) together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    OptiScaler,
    Unlocker,
}

impl Part {
    fn word(self) -> &'static str {
        match self {
            Part::OptiScaler => "optiscaler",
            Part::Unlocker => "unlocker",
        }
    }
}

/// Every name the manifest may hold: a name read from it that is not one of these is dropped, so
/// that a changed manifest never has a file outside this set removed.
fn known(name: &str) -> bool {
    OPTISCALER_FILES.iter().chain(UNLOCKER_FILES.iter()).any(|n| n.eq_ignore_ascii_case(name))
        || MEMBERS.iter().any(|m| m.to.eq_ignore_ascii_case(name))
        || UNLOCKER_TEXTS.iter().any(|(_, to, _)| to.eq_ignore_ascii_case(name))
        || NOTICE_NAME.eq_ignore_ascii_case(name)
}

/// A file the launcher installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub part: Part,
    /// Its name in `bin` (`dxgi.dll`, `optiscaler-licenses\XeSS_LICENSE.txt`).
    pub name: String,
    pub sha: String,
}

/// `bin\optiscaler-installed.txt`: the versions installed and each file with its SHA-256.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub optiscaler: Option<String>,
    pub unlocker: Option<String>,
    pub files: Vec<Entry>,
}

impl Manifest {
    pub fn parse(text: &str) -> Manifest {
        let mut m = Manifest::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "optiscaler" if !value.is_empty() => m.optiscaler = Some(value.to_owned()),
                "unlocker" if !value.is_empty() => m.unlocker = Some(value.to_owned()),
                "file" => {
                    let mut p = value.splitn(3, ' ');
                    let (Some(part), Some(sha), Some(name)) = (p.next(), p.next(), p.next()) else { continue };
                    let part = match part {
                        "optiscaler" => Part::OptiScaler,
                        "unlocker" => Part::Unlocker,
                        _ => continue,
                    };
                    let name = name.trim();
                    if sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && known(name) {
                        m.files.push(Entry { part, name: name.to_owned(), sha: sha.to_ascii_uppercase() });
                    }
                }
                _ => {}
            }
        }
        m
    }

    pub fn text(&self) -> String {
        let mut out = String::from(
            "# Written by the Clancy launcher: what it installed for frame generation through OptiScaler.\r\n\
             # Turning it off on the Mods page removes these files where they are unchanged.\r\n",
        );
        if let Some(v) = &self.optiscaler {
            out.push_str(&format!("optiscaler = {v}\r\n"));
        }
        if let Some(v) = &self.unlocker {
            out.push_str(&format!("unlocker = {v}\r\n"));
        }
        for e in &self.files {
            out.push_str(&format!("file = {} {} {}\r\n", e.part.word(), e.sha, e.name));
        }
        out
    }

    pub fn load(bin: &Path) -> Manifest {
        std::fs::read_to_string(bin.join(MANIFEST)).map(|t| Manifest::parse(&t)).unwrap_or_default()
    }

    fn is_empty(&self) -> bool {
        self.optiscaler.is_none() && self.unlocker.is_none() && self.files.is_empty()
    }

    /// Written into `bin`; with nothing in it, the file removed.
    fn save(&self, bin: &Path) -> std::io::Result<()> {
        let path = bin.join(MANIFEST);
        if self.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::write(path, self.text())
    }

    fn has(&self, name: &str) -> bool {
        self.files.iter().any(|e| e.name.eq_ignore_ascii_case(name))
    }
}

fn sha_of(path: &Path) -> Option<String> {
    path.is_file().then(|| clancy_net::sha256_file(path).ok()).flatten()
}

/// What is in `bin` now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub manifest: Manifest,
    /// The launcher's files that are gone or changed since (`OptiScaler.ini` once OptiScaler's
    /// menu saved it, a newer `dxgi.dll` put over it).
    pub changed: Vec<String>,
    /// OptiScaler's files there that the launcher did not install.
    pub foreign: Vec<String>,
    /// The same of MFG Unlocker's.
    pub foreign_unlocker: Vec<String>,
}

pub fn state(bin: &Path) -> State {
    let manifest = Manifest::load(bin);
    let changed = manifest.files.iter().filter(|e| sha_of(&bin.join(&e.name)).as_deref() != Some(e.sha.as_str())).map(|e| e.name.clone()).collect();
    let foreign = |names: &[&str]| -> Vec<String> { names.iter().filter(|n| bin.join(n).exists() && !manifest.has(n)).map(|n| (*n).to_owned()).collect() };
    State { foreign: foreign(&OPTISCALER_FILES), foreign_unlocker: foreign(&UNLOCKER_FILES), changed, manifest }
}

/// `text` (an ini file) with each `(section, key, value)` of `keys` set: the key's line in its
/// section given the value (the first such line; `;` lines are comments), else a line added at
/// the end of the section, else the section added at the end. Every other line, and the file's
/// line ends, as they were. Sections and keys without regard to case.
pub fn set_keys(text: &str, keys: &[(&str, &str, &str)]) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for &(section, key, value) in keys {
        let mut current = String::new();
        let mut end = None;
        let mut done = false;
        for (i, line) in lines.iter_mut().enumerate() {
            let t = line.trim();
            if let Some(name) = t.strip_prefix('[').and_then(|l| l.split(']').next()) {
                current = name.trim().to_owned();
                if current.eq_ignore_ascii_case(section) {
                    end = Some(i + 1);
                }
                continue;
            }
            if !current.eq_ignore_ascii_case(section) || t.is_empty() || t.starts_with(';') || t.starts_with('#') {
                continue;
            }
            end = Some(i + 1);
            if let Some((k, _)) = t.split_once('=')
                && k.trim().eq_ignore_ascii_case(key)
            {
                *line = format!("{}={value}", k.trim());
                done = true;
                break;
            }
        }
        if !done {
            match end {
                Some(at) => lines.insert(at, format!("{key}={value}")),
                None => {
                    lines.push(String::new());
                    lines.push(format!("[{section}]"));
                    lines.push(format!("{key}={value}"));
                }
            }
        }
    }
    let mut out = lines.join(nl);
    if text.ends_with('\n') {
        out.push_str(nl);
    }
    out
}

/// Whether an archive's name for a file is a plain relative path (no `..`, no root, no drive).
fn safe_name(name: &str) -> bool {
    let n = name.replace('\\', "/");
    !n.is_empty() && !n.starts_with('/') && !n.contains(':') && n.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

/// The files of the 7z `archive` named in `wanted` (as the archive names them, `/` between
/// folders), each written into `dir` under its index in `wanted` (never under a name of the
/// archive's); the paths, in `wanted`'s order. A name missing from the archive is an error.
pub fn extract_7z(archive: &Path, dir: &Path, wanted: &[&str], say: &dyn Fn(String)) -> Result<Vec<PathBuf>> {
    use sevenz_rust2::{ArchiveReader, Password};
    std::fs::create_dir_all(dir)?;
    let mut reader = ArchiveReader::open(archive, Password::empty()).with_context(|| format!("reading {}", archive.display()))?;
    let mut got: Vec<Option<PathBuf>> = vec![None; wanted.len()];
    let mut left = wanted.len();
    reader
        .for_each_entries(|entry, data| {
            if left == 0 {
                return Ok(false);
            }
            let name = entry.name.replace('\\', "/");
            let at = (!entry.is_directory && safe_name(&name)).then(|| wanted.iter().position(|w| *w == name)).flatten();
            match at {
                Some(i) if got[i].is_none() => {
                    say(format!("OptiScaler: {}", wanted[i]));
                    let to = dir.join(i.to_string());
                    let mut file = std::fs::File::create(&to)?;
                    std::io::copy(data, &mut file)?;
                    got[i] = Some(to);
                    left -= 1;
                }
                // In a solid archive every file before the ones wanted is read through.
                _ => {
                    std::io::copy(data, &mut std::io::sink())?;
                }
            }
            Ok(true)
        })
        .with_context(|| format!("unpacking {}", archive.display()))?;
    wanted
        .iter()
        .zip(got)
        .map(|(w, p)| p.with_context(|| format!("{w} is not in {}", archive.display())))
        .collect()
}

fn signed_by(path: &Path, who: &str) -> bool {
    clancy_net::signer(path).is_ok_and(|s| s.contains(who))
}

/// `url` into `to`, checked against `size` (when given) and `sha`.
fn fetch(url: &str, to: &Path, size: Option<u64>, sha: &str, say: &dyn Fn(String)) -> Result<()> {
    let name = to.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    clancy_net::download(url, to, |done, total| {
        say(match total {
            Some(t) if t > 0 => format!("{name}: {} / {} MB", done >> 20, (t >> 20).max(1)),
            _ => format!("{name}: {} MB", done >> 20),
        })
    })
    .with_context(|| format!("download of {url}"))?;
    let len = std::fs::metadata(to)?.len();
    let got = clancy_net::sha256_file(to)?;
    if size.is_some_and(|s| s != len) || got != sha {
        let _ = std::fs::remove_file(to);
        bail!("{url} is not the file expected (SHA-256 {got}, {len} bytes); not installed");
    }
    Ok(())
}

/// Files placed into `bin`, and the manifest written after each; on a failure the ones of this
/// install are taken away again and the manifest put back as it was.
struct Placing<'a> {
    bin: &'a Path,
    before: Manifest,
    now: Manifest,
    placed: Vec<PathBuf>,
}

impl<'a> Placing<'a> {
    fn new(bin: &'a Path, manifest: Manifest) -> Self {
        Placing { bin, before: manifest.clone(), now: manifest, placed: Vec::new() }
    }

    /// `from` copied to `name` in `bin`, which must then have `sha` (or, for a file written here,
    /// any: `sha` `None`).
    fn put(&mut self, part: Part, from: &Path, name: &str, sha: Option<&str>) -> Result<()> {
        let to = self.bin.join(name);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if to.exists() && !self.now.has(name) {
            bail!("{} is already there and was not put there by the launcher", to.display());
        }
        std::fs::copy(from, &to).with_context(|| format!("copying to {}", to.display()))?;
        self.placed.push(to.clone());
        let got = clancy_net::sha256_file(&to)?;
        if sha.is_some_and(|s| s != got) {
            bail!("{} failed its SHA-256 check", to.display());
        }
        self.now.files.retain(|e| !e.name.eq_ignore_ascii_case(name));
        self.now.files.push(Entry { part, name: name.to_owned(), sha: got });
        self.now.save(self.bin)?;
        Ok(())
    }

    fn undo(self) {
        for p in self.placed.iter().rev() {
            let _ = std::fs::remove_file(p);
        }
        let _ = self.before.save(self.bin);
        let _ = std::fs::remove_dir(self.bin.join(LICENSE_DIR));
    }
}

/// Installs `part` into `bin` (the folder of `clancy.exe`); the lines of what was done. MFG
/// Unlocker needs OptiScaler installed first.
pub fn install(bin: &Path, part: Part, progress: &Progress) -> Result<Vec<String>> {
    let say = |s: String| {
        if let Ok(mut p) = progress.lock() {
            *p = s;
        }
    };
    let st = state(bin);
    let foreign = match part {
        Part::OptiScaler => &st.foreign,
        Part::Unlocker => &st.foreign_unlocker,
    };
    if !foreign.is_empty() {
        bail!("{} in {} were not put there by the launcher: nothing was installed", foreign.join(", "), bin.display());
    }
    match part {
        Part::OptiScaler if st.manifest.optiscaler.is_some() => return Ok(vec![format!("OptiScaler: already in {}", bin.display())]),
        Part::Unlocker if st.manifest.unlocker.is_some() => return Ok(vec![format!("MFG Unlocker: already in {}", bin.display())]),
        Part::Unlocker if st.manifest.optiscaler.is_none() => bail!("MFG Unlocker is installed here with OptiScaler only"),
        _ => {}
    }
    let temp = std::env::temp_dir().join("clancy-optiscaler");
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp)?;
    let mut placing = Placing::new(bin, st.manifest);
    let result = match part {
        Part::OptiScaler => install_optiscaler(&temp, &mut placing, &say),
        Part::Unlocker => install_unlocker(&temp, &mut placing, &say),
    };
    let _ = std::fs::remove_dir_all(&temp);
    match result {
        Ok(lines) => Ok(lines),
        Err(e) => {
            placing.undo();
            Err(e)
        }
    }
}

fn install_optiscaler(temp: &Path, placing: &mut Placing, say: &dyn Fn(String)) -> Result<Vec<String>> {
    let pkg = temp.join("Optiscaler_0.9.5-final.20261116.7z");
    fetch(URL, &pkg, Some(SIZE), SHA, say)?;
    let mut wanted: Vec<&str> = MEMBERS.iter().map(|m| m.from).collect();
    wanted.push(INI_FROM);
    let got = extract_7z(&pkg, &temp.join("x"), &wanted, say)?;
    let _ = std::fs::remove_file(&pkg);
    for (m, path) in MEMBERS.iter().zip(&got) {
        if sha_of(path).as_deref() != Some(m.sha) {
            bail!("{} failed its SHA-256 check", m.from);
        }
        if let Some(who) = m.signer
            && !signed_by(path, who)
        {
            bail!("{} is not signed by {who}", m.from);
        }
    }
    let ini = &got[MEMBERS.len()];
    if sha_of(ini).as_deref() != Some(INI_SHA) {
        bail!("{INI_FROM} failed its SHA-256 check");
    }
    let text = String::from_utf8(std::fs::read(ini)?).context("OptiScaler.ini is not UTF-8")?;
    let ini_set = temp.join("OptiScaler.ini");
    std::fs::write(&ini_set, set_keys(&text, &INI_KEYS))?;
    let notice = temp.join("OptiScaler.txt");
    std::fs::write(
        &notice,
        format!(
            "OptiScaler {VERSION} (dxgi.dll and OptiScaler.ini in this folder) is free software by its authors under the GNU General\r\n\
             Public License, version 3: {PAGE}\r\n\
             Its source: https://github.com/optiscaler/OptiScaler/tree/v{VERSION}\r\n\
             libxess_fg.dll and libxell.dll are Intel's XeSS frame generation and XeLL, under XeSS_LICENSE.txt.\r\n\
             The Clancy launcher downloaded them from that release (Mods page); Clancy does not ship them.\r\n"
        ),
    )?;
    say("OptiScaler: copying".to_owned());
    for (m, path) in MEMBERS.iter().zip(&got) {
        placing.put(Part::OptiScaler, path, m.to, Some(m.sha))?;
    }
    placing.put(Part::OptiScaler, &ini_set, "OptiScaler.ini", None)?;
    placing.put(Part::OptiScaler, &notice, NOTICE_NAME, None)?;
    placing.now.optiscaler = Some(VERSION.to_owned());
    placing.now.save(placing.bin)?;
    Ok(vec![format!("OptiScaler {VERSION}: installed in {} (SHA-256 checked; Intel's files signed by Intel)", placing.bin.display())])
}

fn install_unlocker(temp: &Path, placing: &mut Placing, say: &dyn Fn(String)) -> Result<Vec<String>> {
    let pkg = temp.join("MFGUnlocker-v1.7.3.zip");
    fetch(UNLOCKER_URL, &pkg, Some(UNLOCKER_SIZE), UNLOCKER_SHA, say)?;
    let x = temp.join("x");
    clancy_net::unzip(&pkg, &x, &[UNLOCKER_DLL.from.to_owned()])?;
    let dll = x.join(UNLOCKER_DLL.from);
    if sha_of(&dll).as_deref() != Some(UNLOCKER_DLL.sha) {
        bail!("{} failed its SHA-256 check", UNLOCKER_DLL.from);
    }
    let mut texts = Vec::new();
    for (i, (url, to, sha)) in UNLOCKER_TEXTS.iter().enumerate() {
        let path = temp.join(format!("text{i}"));
        fetch(url, &path, None, sha, say)?;
        texts.push((path, *to, *sha));
    }
    placing.put(Part::Unlocker, &dll, UNLOCKER_DLL.to, Some(UNLOCKER_DLL.sha))?;
    for (path, to, sha) in &texts {
        placing.put(Part::Unlocker, path, to, Some(sha))?;
    }
    placing.now.unlocker = Some(UNLOCKER_VERSION.to_owned());
    placing.now.save(placing.bin)?;
    Ok(vec![format!("MFG Unlocker {UNLOCKER_VERSION}: installed in {} as winmm.dll (SHA-256 checked)", placing.bin.display())])
}

/// What turning a part off did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removed {
    pub removed: Vec<String>,
    /// Changed since they were installed: left where they are (and no longer the launcher's).
    pub kept: Vec<String>,
}

/// Removes `part` from `bin` (OptiScaler takes MFG Unlocker with it): each of its files the
/// manifest names, where unchanged.
pub fn remove(bin: &Path, part: Part) -> Result<Removed> {
    let mut m = Manifest::load(bin);
    let goes = |p: Part| part == Part::OptiScaler || p == Part::Unlocker;
    let mut done = Removed::default();
    let mut left = Vec::new();
    for e in std::mem::take(&mut m.files) {
        if !goes(e.part) {
            left.push(e);
            continue;
        }
        let path = bin.join(&e.name);
        match sha_of(&path) {
            None if !path.exists() => {}
            Some(sha) if sha == e.sha => {
                if let Err(err) = std::fs::remove_file(&path) {
                    // Kept in the manifest: still the launcher's, to be removed later.
                    left.push(e);
                    m.files = left;
                    m.save(bin)?;
                    return Err(err).with_context(|| format!("removing {}", path.display()));
                }
                done.removed.push(e.name);
            }
            _ => done.kept.push(e.name),
        }
    }
    m.files = left;
    m.unlocker = None;
    if part == Part::OptiScaler {
        m.optiscaler = None;
    }
    m.save(bin)?;
    let _ = std::fs::remove_dir(bin.join(LICENSE_DIR));
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clancy-launcher-optiscaler-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const INI: &str = "; ---\r\n[Upscalers]\r\n; Dx12Upscaler=xess\r\nDx11Upscaler=auto\r\nDx12Upscaler=auto\r\n\r\n[FrameGen]\r\n; Enables\r\nEnabled=auto\r\nFGInput=auto\r\n\r\n\r\n[DLSS]\r\nEnabled=auto\r\nRenderPresetOverride=auto\r\n";

    #[test]
    fn the_guides_lines_are_set_in_their_sections_and_the_rest_kept() {
        let out = set_keys(INI, &INI_KEYS);
        assert_eq!(
            out,
            "; ---\r\n[Upscalers]\r\n; Dx12Upscaler=xess\r\nDx11Upscaler=auto\r\nDx12Upscaler=dlss\r\n\r\n[FrameGen]\r\n; Enables\r\nEnabled=true\r\nFGInput=dlssg\r\nFGOutput=xefg\r\n\r\n\r\n[DLSS]\r\nEnabled=auto\r\nRenderPresetOverride=auto\r\n\r\n[XeFG]\r\nInterpolationCount=1\r\n"
        );
        // Set again: the same.
        assert_eq!(set_keys(&out, &INI_KEYS), out);
        // Keys and sections without regard to case, spaces around `=` dropped.
        assert_eq!(set_keys("[framegen]\nfginput = auto\n", &[("FrameGen", "FGInput", "dlssg")]), "[framegen]\nfginput=dlssg\n");
    }

    #[test]
    fn an_archive_name_outside_its_folder_is_never_taken() {
        for good in ["OptiScaler.dll", "Licenses/XeSS_LICENSE.txt", r"Licenses\XeSS_LICENSE.txt"] {
            assert!(safe_name(good), "{good}");
        }
        for bad in ["", "/dxgi.dll", "../dxgi.dll", "a/../../b", r"..\b", "C:/x.dll", "a//b", "./a"] {
            assert!(!safe_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_manifest_reads_back_and_drops_names_it_does_not_know() {
        let mut m = Manifest { optiscaler: Some("0.9.5".into()), unlocker: Some("1.7.3".into()), files: Vec::new() };
        let sha = "AB".repeat(32);
        m.files.push(Entry { part: Part::OptiScaler, name: "dxgi.dll".into(), sha: sha.clone() });
        m.files.push(Entry { part: Part::Unlocker, name: r"optiscaler-licenses\MFG-Unlocker-NOTICE.md".into(), sha: sha.clone() });
        assert_eq!(Manifest::parse(&m.text()), m);
        let odd = format!("file = optiscaler {sha} ..\\..\\Windows\\x.dll\nfile = optiscaler {sha} clancy.exe\nfile = other {sha} dxgi.dll\nfile = optiscaler 12 dxgi.dll\n");
        assert_eq!(Manifest::parse(&odd), Manifest::default());
    }

    fn put(dir: &Path, name: &str, bytes: &[u8]) -> Entry {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        Entry { part: Part::OptiScaler, name: name.into(), sha: clancy_net::sha256_file(&p).unwrap() }
    }

    #[test]
    fn files_the_launcher_did_not_install_are_foreign_and_changed_ones_are_said() {
        let bin = scratch("state");
        assert_eq!(state(&bin), State::default());
        std::fs::write(bin.join("dxgi.dll"), b"someone else's").unwrap();
        std::fs::write(bin.join("winmm.dll"), b"another mod").unwrap();
        let st = state(&bin);
        assert_eq!(st.foreign, ["dxgi.dll"]);
        assert_eq!(st.foreign_unlocker, ["winmm.dll"]);
        std::fs::remove_file(bin.join("dxgi.dll")).unwrap();
        let ini = put(&bin, "OptiScaler.ini", b"[FrameGen]\r\nEnabled=true\r\n");
        let lib = put(&bin, "libxell.dll", b"lib");
        let m = Manifest { optiscaler: Some(VERSION.into()), unlocker: None, files: vec![ini, lib] };
        m.save(&bin).unwrap();
        let st = state(&bin);
        assert!(st.foreign.is_empty() && st.changed.is_empty(), "{st:?}");
        std::fs::write(bin.join("OptiScaler.ini"), b"[FrameGen]\r\nEnabled=false\r\n").unwrap();
        assert_eq!(state(&bin).changed, ["OptiScaler.ini"]);
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn turning_off_removes_only_the_launchers_unchanged_files() {
        let bin = scratch("remove");
        let a = put(&bin, "dxgi.dll", b"optiscaler");
        let b = put(&bin, "OptiScaler.ini", b"ini");
        let c = put(&bin, r"optiscaler-licenses\XeSS_LICENSE.txt", b"licence");
        let mut u = put(&bin, "winmm.dll", b"unlocker");
        u.part = Part::Unlocker;
        let gone = Entry { part: Part::OptiScaler, name: "libxell.dll".into(), sha: "CD".repeat(32) };
        let m = Manifest { optiscaler: Some(VERSION.into()), unlocker: Some(UNLOCKER_VERSION.into()), files: vec![a, b, c, u, gone] };
        m.save(&bin).unwrap();
        // The user's own files beside them.
        std::fs::write(bin.join("libxess.dll"), b"user's").unwrap();
        std::fs::write(bin.join("OptiScaler.ini"), b"ini saved by OptiScaler's menu").unwrap();
        // MFG Unlocker alone first.
        let r = remove(&bin, Part::Unlocker).unwrap();
        assert_eq!(r, Removed { removed: vec!["winmm.dll".into()], kept: vec![] });
        let left = Manifest::load(&bin);
        assert_eq!((left.optiscaler.as_deref(), left.unlocker.as_deref(), left.files.len()), (Some(VERSION), None, 4));
        let r = remove(&bin, Part::OptiScaler).unwrap();
        assert_eq!(r.removed, ["dxgi.dll", r"optiscaler-licenses\XeSS_LICENSE.txt"]);
        assert_eq!(r.kept, ["OptiScaler.ini"]);
        assert!(!bin.join(MANIFEST).exists() && !bin.join(LICENSE_DIR).exists());
        assert!(bin.join("libxess.dll").is_file() && bin.join("OptiScaler.ini").is_file());
        // The ini left is the user's now: it blocks an install until removed.
        assert_eq!(state(&bin).foreign, ["OptiScaler.ini"]);
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn a_failed_install_takes_its_files_away_again() {
        let bin = scratch("undo");
        let src = bin.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a"), b"a").unwrap();
        let mut p = Placing::new(&bin, Manifest::default());
        p.put(Part::OptiScaler, &src.join("a"), "dxgi.dll", None).unwrap();
        assert!(Manifest::load(&bin).has("dxgi.dll"));
        assert!(p.put(Part::OptiScaler, &src.join("a"), "libxell.dll", Some(&"00".repeat(32))).is_err());
        p.undo();
        assert!(!bin.join("dxgi.dll").exists() && !bin.join("libxell.dll").exists() && !bin.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&bin);
    }

    /// The whole install from the pinned releases into an empty folder, then turned off again
    /// (downloads about 72 MB: `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn installs_from_the_pinned_releases_and_removes_all_it_installed() {
        let bin = scratch("network");
        let progress: Progress = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        install(&bin, Part::OptiScaler, &progress).unwrap();
        install(&bin, Part::Unlocker, &progress).unwrap();
        let st = state(&bin);
        assert_eq!((st.manifest.optiscaler.as_deref(), st.manifest.unlocker.as_deref()), (Some(VERSION), Some(UNLOCKER_VERSION)));
        assert!(st.changed.is_empty() && st.foreign.is_empty() && st.foreign_unlocker.is_empty(), "{st:?}");
        for name in ["dxgi.dll", "OptiScaler.ini", "libxess_fg.dll", "libxell.dll", "winmm.dll", r"optiscaler-licenses\XeSS_LICENSE.txt", r"optiscaler-licenses\OptiScaler.txt", r"optiscaler-licenses\MFG-Unlocker-LICENSE.txt", r"optiscaler-licenses\MFG-Unlocker-NOTICE.md"] {
            assert!(bin.join(name).is_file(), "{name}");
        }
        let ini = std::fs::read_to_string(bin.join("OptiScaler.ini")).unwrap();
        assert!(ini.contains("\r\nFGOutput=xefg\r\n") && ini.contains("\r\nDx12Upscaler=dlss\r\n"));
        let r = remove(&bin, Part::OptiScaler).unwrap();
        assert_eq!((r.removed.len(), r.kept.len()), (9, 0), "{r:?}");
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 0, "nothing left");
        let _ = std::fs::remove_dir_all(&bin);
    }

    /// The pinned archive, read as the install reads it, where it was downloaded by hand
    /// (`CLANCY_OPTISCALER_7Z`); skipped otherwise.
    #[test]
    fn the_pinned_archive_gives_every_file_with_its_sha() {
        let Some(archive) = std::env::var_os("CLANCY_OPTISCALER_7Z").map(PathBuf::from) else { return };
        let dir = scratch("archive");
        let mut wanted: Vec<&str> = MEMBERS.iter().map(|m| m.from).collect();
        wanted.push(INI_FROM);
        let got = extract_7z(&archive, &dir, &wanted, &|_| {}).unwrap();
        for (m, p) in MEMBERS.iter().zip(&got) {
            assert_eq!(sha_of(p).as_deref(), Some(m.sha), "{}", m.from);
        }
        assert_eq!(sha_of(&got[MEMBERS.len()]).as_deref(), Some(INI_SHA));
        let text = std::fs::read_to_string(&got[MEMBERS.len()]).unwrap();
        let set = set_keys(&text, &INI_KEYS);
        for line in ["Dx12Upscaler=dlss", "FGInput=dlssg", "FGOutput=xefg", "InterpolationCount=1"] {
            assert!(set.lines().any(|l| l == line), "{line}");
        }
        assert_eq!(set.lines().count(), text.lines().count(), "every line kept, none added");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

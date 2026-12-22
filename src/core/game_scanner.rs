use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Known-game executables smaller than this are treated as stubs.
pub const MIN_KNOWN_EXE_BYTES: u64 = 64 * 1024;
/// Unknown game folders must contain at least one executable of this size.
pub const MIN_UNKNOWN_EXE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum directory depth visited below a library root.
pub const MAX_SCAN_DEPTH: usize = 5;

/// A locally discovered game executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedGame {
    /// Normalized key, e.g. `valorant`, `lol`, `crossfire`, `nzm`, or a folder slug.
    pub id: String,
    /// User-facing display name for the preset or game folder.
    pub display_name: String,
    /// Executable basename, e.g. `VALORANT-Win64-Shipping.exe`.
    pub exe_name: String,
    /// Clean absolute path on disk.
    pub exe_path: PathBuf,
    /// Library the game was found through, e.g. `WeGame`, `Steam`, `Riot`, `Epic`, `Local`.
    pub source: &'static str,
    /// True for the built-in competitive presets.
    pub is_competitive: bool,
}

/// A recognized game preset shared by the scanner and the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownGamePreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub subtitle: &'static str,
    pub exe_name: &'static str,
    pub is_competitive: bool,
}

impl KnownGamePreset {
    /// Whether `value` (an executable name or path) refers to this preset.
    pub fn matches_exe(&self, value: &str) -> bool {
        let file = crate::core::process_manager::normalize_exe_name(value);
        file.eq_ignore_ascii_case(self.exe_name)
            || (self.id == "crossfire" && file.eq_ignore_ascii_case("crossfire_x64.exe"))
    }
}

/// Recognized games, ordered with the competitive presets first.
pub const KNOWN_GAMES: &[KnownGamePreset] = &[
    KnownGamePreset {
        id: "valorant",
        display_name: "无畏契约",
        subtitle: "VALORANT",
        exe_name: "VALORANT-Win64-Shipping.exe",
        is_competitive: true,
    },
    KnownGamePreset {
        id: "lol",
        display_name: "英雄联盟",
        subtitle: "LEAGUE OF LEGENDS",
        exe_name: "League of Legends.exe",
        is_competitive: true,
    },
    KnownGamePreset {
        id: "crossfire",
        display_name: "穿越火线",
        subtitle: "CROSSFIRE",
        exe_name: "crossfire.exe",
        is_competitive: true,
    },
    KnownGamePreset {
        id: "nzm",
        display_name: "逆战：未来",
        subtitle: "NZM FUTURE",
        exe_name: "NZMClient.exe",
        is_competitive: true,
    },
    KnownGamePreset {
        id: "cs2",
        display_name: "CS2",
        subtitle: "COUNTER-STRIKE 2",
        exe_name: "cs2.exe",
        is_competitive: false,
    },
];

const LIBRARY_ROOTS: &[(&str, &str)] = &[
    (r"WeGameApps\rail_apps", "WeGame"),
    (r"WeGameApps", "WeGame"),
    (r"Program Files (x86)\Steam\steamapps\common", "Steam"),
    (r"Program Files\Steam\steamapps\common", "Steam"),
    (r"SteamLibrary\steamapps\common", "Steam"),
    (r"Riot Games", "Riot"),
    (r"Program Files\Epic Games", "Epic"),
    (r"Program Files (x86)\Epic Games", "Epic"),
    (r"Epic Games", "Epic"),
    (r"GOG Games", "GOG"),
    (r"GOG Galaxy\Games", "GOG"),
    (r"Program Files (x86)\GOG Galaxy\Games", "GOG"),
    (r"Program Files\EA Games", "EA"),
    (r"Program Files (x86)\Origin Games", "EA"),
    (r"Program Files (x86)\EA Games", "EA"),
    (
        r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
        "Ubisoft",
    ),
    (
        r"Program Files\Ubisoft\Ubisoft Game Launcher\games",
        "Ubisoft",
    ),
    (r"Program Files (x86)\Battle.net", "Battle.net"),
    (r"Program Files\Battle.net", "Battle.net"),
    (r"XboxGames", "Xbox"),
    (r"Program Files\HoYoPlay\games", "HoYoPlay"),
    (r"Games", "Local"),
];

const STEAM_CONFIG_ROOTS: &[&str] = &[
    r"Program Files (x86)\Steam\steamapps\libraryfolders.vdf",
    r"Program Files\Steam\steamapps\libraryfolders.vdf",
];

const SKIPPED_FOLDERS: &[&str] = &[
    "steamworks shared",
    "wallpaper_engine",
    "dependency_shared",
    "common_apps",
    "downloading",
    "rail_user_data",
    "rail_apps",
    "tcls",
    "wegamelauncher",
];

const EXCLUDED_EXE_KEYWORDS: &[&str] = &[
    "crash",
    "updater",
    "update",
    "uninstall",
    "unins",
    "redist",
    "vcredist",
    "helper",
    "browser",
    "anticheat",
    "anti-cheat",
    "easyanti",
    "battleye",
    "beservice",
    "report",
    "setup",
    "install",
    "dump",
    "webhelper",
    "dxsetup",
    "oalinst",
    "dotnet",
    "service",
    "sguard",
    "tenprotect",
    "tensafe",
    "ace-service",
    "ace-guard",
    "ace-tray",
    "ace-base",
    "ace-drv",
    "ace-helper",
    "vgc",
    "vgtray",
];

/// Scan the standard library roots on present local drives.
/// Missing or unreadable drives and folders are skipped silently.
pub fn scan_local_games() -> Vec<DetectedGame> {
    scan_roots(&standard_roots(), MAX_SCAN_DEPTH)
}

/// Enumerate drives that are present and safe to probe without blocking.
///
/// `GetLogicalDrives` lists only currently present drive letters, avoiding
/// `Path::is_dir` probes on absent letters. Remote drives are skipped because
/// metadata calls on mapped network shares can stall startup; removable local
/// drives remain eligible for game libraries. On non-Windows systems the
/// original `C:` through `Z:` range is returned.
fn available_drive_letters() -> Vec<char> {
    #[cfg(windows)]
    {
        // SAFETY: GetLogicalDrives takes no arguments and only returns a bitmask.
        let mask = unsafe { win_drives::GetLogicalDrives() };
        drive_letters_from_mask(mask)
            .into_iter()
            .filter(|letter| {
                let root = [*letter as u16, b':' as u16, b'\\' as u16, 0];
                // SAFETY: root is a NUL-terminated UTF-16 buffer valid for this call.
                let drive_type = unsafe { win_drives::GetDriveTypeW(root.as_ptr()) };
                is_local_drive_type(drive_type)
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        ('C'..='Z').collect()
    }
}

#[cfg(windows)]
mod win_drives {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetLogicalDrives() -> u32;
        pub fn GetDriveTypeW(root_path_name: *const u16) -> u32;
    }
}

#[cfg(any(windows, test))]
fn drive_letters_from_mask(mask: u32) -> Vec<char> {
    ('C'..='Z')
        .filter(|letter| {
            let bit = *letter as u32 - 'A' as u32;
            mask & (1_u32 << bit) != 0
        })
        .collect()
}

#[cfg(any(windows, test))]
fn is_local_drive_type(drive_type: u32) -> bool {
    const DRIVE_UNKNOWN: u32 = 0;
    const DRIVE_NO_ROOT_DIR: u32 = 1;
    const DRIVE_REMOTE: u32 = 4;
    !matches!(drive_type, DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR | DRIVE_REMOTE)
}

fn standard_roots() -> Vec<(PathBuf, &'static str)> {
    let mut roots = Vec::new();
    for letter in available_drive_letters() {
        let drive = format!("{letter}:\\");
        let drive_path = Path::new(&drive);
        if !drive_path.is_dir() {
            continue;
        }
        for (relative, source) in LIBRARY_ROOTS {
            let path = drive_path.join(relative);
            if path.is_dir() && !roots.iter().any(|(existing, _)| existing == &path) {
                roots.push((path, *source));
            }
        }
        for relative in STEAM_CONFIG_ROOTS {
            let config_path = drive_path.join(relative);
            let Ok(content) = std::fs::read_to_string(&config_path) else {
                continue;
            };
            for library in parse_steam_library_paths(&content) {
                let common = library.join("steamapps").join("common");
                if common.is_dir() && !roots.iter().any(|(existing, _)| existing == &common) {
                    roots.push((common, "Steam"));
                }
            }
        }
    }
    roots
}

/// Extract library paths from a Steam `libraryfolders.vdf` file.
fn parse_steam_library_paths(content: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"path\"") else {
            continue;
        };
        let Some(value) = rest.trim().strip_prefix('"') else {
            continue;
        };
        let Some(value) = value.strip_suffix('"') else {
            continue;
        };
        let unescaped = value.replace("\\\\", "\\");
        if !unescaped.trim().is_empty() {
            paths.push(PathBuf::from(unescaped));
        }
    }
    paths
}

fn scan_roots(roots: &[(PathBuf, &'static str)], max_depth: usize) -> Vec<DetectedGame> {
    let mut detected = Vec::new();
    for (root, source) in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let folder = entry.path();
            let folder_name = entry.file_name().to_string_lossy().to_string();
            if is_skipped_folder(&folder_name) {
                continue;
            }
            if let Some(game) = detect_in_folder(&folder, &folder_name, source, max_depth) {
                detected.push(game);
            }
        }
    }
    let mut games = deduplicate(detected);
    sort_detected_games(&mut games);
    games
}

fn detect_in_folder(
    folder: &Path,
    folder_name: &str,
    source: &'static str,
    max_depth: usize,
) -> Option<DetectedGame> {
    let mut files = Vec::new();
    collect_files(folder, 1, max_depth, &mut files);

    for preset in KNOWN_GAMES {
        let mut chosen: Option<(u8, u64, PathBuf)> = None;
        for (path, size) in &files {
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let is_target = preset.matches_exe(file_name);
            if !is_target || *size < MIN_KNOWN_EXE_BYTES {
                continue;
            }
            let priority = known_exe_priority(path, file_name);
            let better = match &chosen {
                None => true,
                Some((best_priority, best_size, _)) => {
                    priority > *best_priority || (priority == *best_priority && size > best_size)
                }
            };
            if better {
                chosen = Some((priority, *size, path.clone()));
            }
        }
        if let Some((_, _, path)) = chosen {
            return Some(detected_from_path(
                preset.id.to_string(),
                preset.display_name.to_string(),
                path,
                source,
                preset.is_competitive,
            ));
        }
    }

    let mut candidate: Option<(u64, PathBuf)> = None;
    for (path, size) in &files {
        if *size < MIN_UNKNOWN_EXE_BYTES {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !ends_with_exe(file_name)
            || is_excluded_exe(file_name)
            || is_utility_directory(folder, path)
        {
            continue;
        }
        if candidate
            .as_ref()
            .is_none_or(|(best_size, _)| size > best_size)
        {
            candidate = Some((*size, path.clone()));
        }
    }
    let (_, path) = candidate?;
    Some(detected_from_path(
        slugify(folder_name),
        folder_name.to_string(),
        path,
        source,
        false,
    ))
}

fn detected_from_path(
    id: String,
    display_name: String,
    path: PathBuf,
    source: &'static str,
    is_competitive: bool,
) -> DetectedGame {
    let clean = clean_path(&path);
    let exe_name = clean
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    DetectedGame {
        id,
        display_name,
        exe_name,
        exe_path: clean,
        source,
        is_competitive,
    }
}

fn collect_files(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<(PathBuf, u64)>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_files(&entry.path(), depth + 1, max_depth, out);
        } else if file_type.is_file() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if !ends_with_exe(&name) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_file() {
                out.push((entry.path(), metadata.len()));
            }
        }
    }
}

fn ends_with_exe(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe")
}

fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() {
        haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        haystack.to_lowercase().contains(needle)
    }
}

fn is_skipped_folder(name: &str) -> bool {
    if name.is_ascii() {
        SKIPPED_FOLDERS
            .iter()
            .any(|folder| name.eq_ignore_ascii_case(folder))
    } else {
        let lower = name.to_lowercase();
        SKIPPED_FOLDERS.contains(&lower.as_str())
    }
}

fn is_excluded_exe(file_name: &str) -> bool {
    EXCLUDED_EXE_KEYWORDS
        .iter()
        .any(|keyword| contains_case_insensitive(file_name, keyword))
}

fn is_utility_directory(folder: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(folder) else {
        return false;
    };
    let Some(parent) = relative.parent() else {
        return false;
    };
    parent.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        ["redist", "directx", "installer"]
            .iter()
            .any(|segment| contains_case_insensitive(name.as_ref(), segment))
    })
}

/// Prefer the 64-bit CrossFire build over a legacy root executable.
fn known_exe_priority(path: &Path, file_name: &str) -> u8 {
    if file_name.eq_ignore_ascii_case("crossfire_x64.exe") {
        return 3;
    }
    if file_name.eq_ignore_ascii_case("crossfire.exe")
        && contains_case_insensitive(&path.to_string_lossy(), r"\x64\")
    {
        return 2;
    }
    1
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "game".to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_path(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canonical.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(drive) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(drive);
    }
    canonical
}

fn deduplicate(games: Vec<DetectedGame>) -> Vec<DetectedGame> {
    let mut by_path: HashMap<String, DetectedGame> = HashMap::new();
    let mut order = Vec::new();
    for game in games {
        let key = game.exe_path.to_string_lossy().to_lowercase();
        match by_path.get(&key) {
            Some(existing) if existing.is_competitive || !game.is_competitive => {
                // Keep the competitive entry when the same executable was found
                // through multiple library roots.
            }
            _ => {
                if !by_path.contains_key(&key) {
                    order.push(key.clone());
                }
                by_path.insert(key, game);
            }
        }
    }
    order
        .into_iter()
        .filter_map(|key| by_path.remove(&key))
        .collect()
}

/// Competitive presets first, then alphabetically by display name.
pub fn sort_detected_games(games: &mut [DetectedGame]) {
    games.sort_by(|a, b| {
        b.is_competitive
            .cmp(&a.is_competitive)
            .then_with(|| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            })
            .then_with(|| a.exe_path.cmp(&b.exe_path))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    fn temp_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-scanner-{label}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn write_sized(path: &Path, size: u64) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let file = std::fs::File::create(path).unwrap();
        file.set_len(size).unwrap();
    }

    #[test]
    fn drive_mask_enumerates_only_present_letters_from_c_to_z() {
        let mask = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 4) | (1 << 25);
        assert_eq!(drive_letters_from_mask(mask), vec!['C', 'E', 'Z']);
        assert!(drive_letters_from_mask(0).is_empty());
    }

    #[test]
    fn local_drive_filter_skips_unknown_no_root_and_remote() {
        assert!(!is_local_drive_type(0));
        assert!(!is_local_drive_type(1));
        assert!(!is_local_drive_type(4));
        assert!(is_local_drive_type(2));
        assert!(is_local_drive_type(3));
        assert!(is_local_drive_type(5));
        assert!(is_local_drive_type(6));
    }

    #[test]
    fn case_insensitive_helpers_preserve_matching() {
        assert!(ends_with_exe("Game.EXE"));
        assert!(!ends_with_exe("Game.exe.bak"));
        assert!(contains_case_insensitive(
            "ACE-Service64.exe",
            "ace-service"
        ));
        assert!(!contains_case_insensitive(
            "Space-Shooter.exe",
            "ace-service"
        ));
        assert!(is_skipped_folder("SteamWorks Shared"));
        assert!(!is_skipped_folder("Steam"));
    }

    #[test]
    fn crossfire_stub_is_skipped_for_x64_executable() {
        let temp = temp_root("crossfire");
        let root = temp.join("WeGameApps").join("rail_apps");
        let game_dir = root.join("穿越火线");
        write_sized(&game_dir.join("crossfire.exe"), 1);
        write_sized(&game_dir.join("x64").join("crossfire.exe"), 256 * 1024);

        let games = scan_roots(&[(root.clone(), "WeGame")], MAX_SCAN_DEPTH);
        let expected = clean_path(&game_dir.join("x64").join("crossfire.exe"));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "crossfire");
        assert_eq!(games[0].display_name, "穿越火线");
        assert_eq!(games[0].exe_name, "crossfire.exe");
        assert_eq!(games[0].exe_path, expected);
        assert_eq!(games[0].source, "WeGame");
        assert!(games[0].is_competitive);

        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn library_roots_cover_common_launchers_with_general_labels() {
        let expected = [
            (r"Program Files\Epic Games", "Epic"),
            (r"Program Files (x86)\Epic Games", "Epic"),
            (r"GOG Games", "GOG"),
            (r"GOG Galaxy\Games", "GOG"),
            (r"Program Files (x86)\GOG Galaxy\Games", "GOG"),
            (r"Program Files\EA Games", "EA"),
            (r"Program Files (x86)\Origin Games", "EA"),
            (r"Program Files (x86)\EA Games", "EA"),
            (
                r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
                "Ubisoft",
            ),
            (
                r"Program Files\Ubisoft\Ubisoft Game Launcher\games",
                "Ubisoft",
            ),
            (r"Program Files (x86)\Battle.net", "Battle.net"),
            (r"Program Files\Battle.net", "Battle.net"),
            (r"XboxGames", "Xbox"),
            (r"Program Files\HoYoPlay\games", "HoYoPlay"),
        ];
        for (relative, source) in expected {
            assert!(
                LIBRARY_ROOTS.contains(&(relative, source)),
                "missing library root {relative} ({source})"
            );
        }
        assert!(LIBRARY_ROOTS
            .iter()
            .all(|(relative, _)| *relative != r"Program Files"));
    }

    #[test]
    fn steam_vdf_parser_extracts_escaped_library_paths() {
        let content = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
	"2"
	{
		"label"		"ignored"
	}
}
"#;
        assert_eq!(
            parse_steam_library_paths(content),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\SteamLibrary"),
            ]
        );
        assert!(parse_steam_library_paths("").is_empty());
    }

    #[test]
    fn known_wegame_and_steam_layouts_are_discovered_with_exact_paths() {
        let temp = temp_root("known");
        let rail_root = temp.join("WeGameApps").join("rail_apps");
        let steam_root = temp.join("Steam").join("steamapps").join("common");

        let valorant = rail_root
            .join("无畏契约(2001715)")
            .join("VALORANT-Win64-Shipping.exe");
        let lol = rail_root
            .join("英雄联盟(1001)")
            .join("League of Legends.exe");
        let nzm = rail_root
            .join("逆战未来")
            .join("Binaries")
            .join("NZMClient.exe");
        let cs2 = steam_root
            .join("Counter-Strike Global Offensive")
            .join("game")
            .join("bin")
            .join("win64")
            .join("cs2.exe");
        for path in [&valorant, &lol, &nzm, &cs2] {
            write_sized(path, 256 * 1024);
        }

        let games = scan_roots(
            &[(rail_root.clone(), "WeGame"), (steam_root.clone(), "Steam")],
            MAX_SCAN_DEPTH,
        );
        let find = |id: &str| games.iter().find(|game| game.id == id).unwrap();
        assert_eq!(find("valorant").exe_path, clean_path(&valorant));
        assert_eq!(find("valorant").display_name, "无畏契约");
        assert_eq!(find("valorant").source, "WeGame");
        assert_eq!(find("lol").exe_path, clean_path(&lol));
        assert_eq!(find("lol").exe_name, "League of Legends.exe");
        assert_eq!(find("nzm").exe_path, clean_path(&nzm));
        assert_eq!(find("nzm").display_name, "逆战：未来");
        assert_eq!(find("cs2").exe_path, clean_path(&cs2));
        assert_eq!(find("cs2").source, "Steam");
        assert!(!find("cs2").is_competitive);
        assert_eq!(games.len(), 4);
        assert!(games[0].is_competitive);
        assert!(!games[group_end(&games)].is_competitive);

        std::fs::remove_dir_all(temp).unwrap();
    }

    fn group_end(games: &[DetectedGame]) -> usize {
        games
            .iter()
            .position(|game| !game.is_competitive)
            .unwrap_or(games.len())
    }

    #[test]
    fn anti_cheat_keywords_do_not_hide_unrelated_game_executables() {
        assert!(is_excluded_exe("ACE-Service64.exe"));
        assert!(!is_excluded_exe("Space-Shooter.exe"));
        assert!(!is_excluded_exe("Palace-Quest.exe"));
        assert!(!is_excluded_exe("Surface-Demo.exe"));

        let temp = temp_root("ace-keyword");
        let root = temp.join("Steam").join("steamapps").join("common");
        let game_dir = root.join("Space Shooter");
        write_sized(&game_dir.join("Space-Shooter.exe"), 2 * 1024 * 1024);
        write_sized(&game_dir.join("ACE-Service64.exe"), 3 * 1024 * 1024);

        let games = scan_roots(&[(root, "Steam")], MAX_SCAN_DEPTH);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].exe_name, "Space-Shooter.exe");
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn crash_updater_uninstall_and_empty_folders_are_ignored() {
        let temp = temp_root("noise");
        let root = temp.join("Steam").join("steamapps").join("common");
        let leftover = root.join("LeftoverFolder");
        std::fs::create_dir_all(&leftover).unwrap();

        let utilities = root.join("OldUtilities");
        write_sized(&utilities.join("Uninstall.exe"), 4 * 1024 * 1024);
        write_sized(&utilities.join("GameUpdater.exe"), 4 * 1024 * 1024);
        write_sized(&utilities.join("CrashReporter.exe"), 4 * 1024 * 1024);
        write_sized(
            &utilities.join("EasyAntiCheat").join("EasyAntiCheat.exe"),
            4 * 1024 * 1024,
        );

        let playable = root.join("Indie Adventure");
        write_sized(&playable.join("CrashHandler.exe"), 5 * 1024 * 1024);
        write_sized(&playable.join("IndieAdventure.exe"), 3 * 1024 * 1024);
        write_sized(&playable.join("tiny_helper.exe"), 1024);

        let games = scan_roots(&[(root.clone(), "Steam")], MAX_SCAN_DEPTH);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].display_name, "Indie Adventure");
        assert_eq!(games[0].id, "indie-adventure");
        assert_eq!(games[0].exe_name, "IndieAdventure.exe");
        assert_eq!(
            games[0].exe_path,
            clean_path(&playable.join("IndieAdventure.exe"))
        );
        assert_eq!(games[0].source, "Steam");
        assert!(!games[0].is_competitive);

        std::fs::remove_dir_all(temp).unwrap();
    }
}

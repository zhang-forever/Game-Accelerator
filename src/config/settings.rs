use crate::ui::theme::UiTheme;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

static CONFIG_DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
const CONFIG_VERSION: u32 = 2;

/// A command-line override isolates portable installations and smoke tests.
pub fn set_config_directory(path: PathBuf) -> Result<(), String> {
    CONFIG_DIRECTORY
        .set(path)
        .map_err(|_| "配置目录已经初始化".to_string())
}

/// Per-game overrides for session-scoped boost options. `None` inherits the
/// global value from [`AppConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    pub enable_high_perf_power: Option<bool>,
    pub enable_game_mode: Option<bool>,
    pub set_high_priority: Option<bool>,
}

impl GameProfile {
    pub fn is_empty(&self) -> bool {
        self.enable_high_perf_power.is_none()
            && self.enable_game_mode.is_none()
            && self.set_high_priority.is_none()
    }
}

/// Session-scoped option overridden by a [`GameProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileField {
    HighPerfPower,
    GameMode,
    HighPriority,
}

/// Missing fields inherit conservative defaults, including older configurations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default)]
    pub config_version: u32,
    pub whitelist: HashSet<String>,
    pub blacklist: HashSet<String>,
    pub selected_game: Option<String>,
    pub enable_game_mode: bool,
    pub enable_high_perf_power: bool,
    pub kill_background_processes: bool,
    pub clean_memory: bool,
    pub set_high_priority: bool,
    #[serde(default)]
    pub ui_theme: UiTheme,
    /// Absolute EXE path used only for the Windows GPU preference registry
    /// value. Independent from the game preset that identifies the process.
    #[serde(default)]
    pub gpu_game_exe_path: Option<String>,
    /// Session-scoped option overrides keyed by [`AppConfig::profile_key_for_game`].
    #[serde(default)]
    pub profiles: HashMap<String, GameProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            whitelist: [
                "System",
                "Registry",
                "svchost.exe",
                "explorer.exe",
                "game-accelerator.exe",
                "MsMpEng.exe",
                "Discord.exe",
                "WeChat.exe",
                "QQ.exe",
                "OneDrive.exe",
                "Dropbox.exe",
                "GoogleDriveFS.exe",
                "VALORANT-Win64-Shipping.exe",
                "League of Legends.exe",
                "crossfire.exe",
                "RiotClientServices.exe",
                "vgc.exe",
                "vgtray.exe",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            // Only a user-selected list may be closed.
            blacklist: HashSet::new(),
            selected_game: None,
            enable_game_mode: true,
            enable_high_perf_power: true,
            kill_background_processes: false,
            clean_memory: false,
            set_high_priority: false,
            ui_theme: UiTheme::default(),
            gpu_game_exe_path: None,
            profiles: HashMap::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let directory = CONFIG_DIRECTORY.get().cloned().unwrap_or_else(|| {
            dirs_next::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("GameAccelerator")
        });
        directory.join("config.toml")
    }

    pub fn load() -> Result<Self, String> {
        Self::load_from(&Self::config_path())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::config_path())
    }

    /// Save the configuration after preserving an existing file as a sibling
    /// backup. Returns the backup path when the previous file was copied.
    pub fn save_with_backup(&self) -> Result<Option<PathBuf>, String> {
        self.save_with_backup_to(&Self::config_path())
    }

    fn save_with_backup_to(&self, path: &Path) -> Result<Option<PathBuf>, String> {
        let backup = copy_to_new_backup(path)?;
        self.save_to(path)?;
        Ok(backup)
    }

    fn load_from(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(content) => {
                let mut config: Self = toml::from_str(&content).map_err(|e| {
                    format!("配置格式错误，原文件已保留（{}）：{}", path.display(), e)
                })?;
                if config.config_version < CONFIG_VERSION {
                    // v1 stored aggressive defaults without a schema version.
                    // Do not treat these defaults as an explicit choice to close apps.
                    config.kill_background_processes = false;
                    config.clean_memory = false;
                    config.set_high_priority = false;
                    config.config_version = CONFIG_VERSION;
                }
                // Older configurations kept the GPU path only in selected_game.
                if config.gpu_game_exe_path.is_none() {
                    if let Some(path) = config
                        .selected_game
                        .as_ref()
                        .filter(|path| path.contains(['\\', '/']))
                    {
                        config.gpu_game_exe_path = Some(path.clone());
                    }
                }
                Ok(config)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("无法读取配置（{}）：{}", path.display(), e)),
        }
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        let content = toml::to_string_pretty(self).map_err(|e| format!("无法生成配置：{}", e))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建配置目录（{}）：{}", parent.display(), e))?;
        }
        atomic_write(path, content.as_bytes())
            .map_err(|e| format!("无法保存配置（{}）：{}", path.display(), e))
    }

    /// Select any executable without changing cleanup options or profiles.
    pub fn select_game(&mut self, exe: &str) {
        self.selected_game = Some(exe.to_string());
    }

    /// Competitive presets never opt into process termination or memory
    /// trimming. The explicit priority preference is kept.
    pub fn select_competitive_game(&mut self, exe: &str) {
        self.selected_game = Some(exe.to_string());
        self.kill_background_processes = false;
        self.clean_memory = false;
    }

    /// Stable profile key for a selected game: the known preset id when the
    /// value matches a preset executable, otherwise the normalized basename.
    pub fn profile_key_for_game(game: &str) -> Option<String> {
        let trimmed = game.trim().trim_matches('"');
        if trimmed.is_empty() {
            return None;
        }
        if let Some(preset) = crate::core::game_scanner::KNOWN_GAMES
            .iter()
            .find(|preset| preset.matches_exe(trimmed))
        {
            return Some(preset.id.to_string());
        }
        let normalized = crate::core::process_manager::normalize_exe_name(trimmed);
        (!normalized.is_empty()).then_some(normalized)
    }

    pub fn active_profile_key(&self) -> Option<String> {
        self.selected_game
            .as_deref()
            .and_then(Self::profile_key_for_game)
    }

    pub fn profile_for_selected(&self) -> Option<&GameProfile> {
        let key = self.active_profile_key()?;
        self.profiles.get(&key)
    }

    pub fn effective_high_perf_power(&self) -> bool {
        self.profile_for_selected()
            .and_then(|profile| profile.enable_high_perf_power)
            .unwrap_or(self.enable_high_perf_power)
    }

    pub fn effective_game_mode(&self) -> bool {
        self.profile_for_selected()
            .and_then(|profile| profile.enable_game_mode)
            .unwrap_or(self.enable_game_mode)
    }

    pub fn effective_high_priority(&self) -> bool {
        self.profile_for_selected()
            .and_then(|profile| profile.set_high_priority)
            .unwrap_or(self.set_high_priority)
    }

    /// Global config with the selected game's overrides applied to the
    /// session-scoped options.
    pub fn effective_boost_config(&self) -> Self {
        let mut config = self.clone();
        config.enable_high_perf_power = self.effective_high_perf_power();
        config.enable_game_mode = self.effective_game_mode();
        config.set_high_priority = self.effective_high_priority();
        config
    }

    pub fn has_custom_profile(&self, game: &str) -> bool {
        Self::profile_key_for_game(game)
            .and_then(|key| self.profiles.get(&key))
            .is_some_and(|profile| !profile.is_empty())
    }

    /// Set or clear (`None`) one override for `game`, dropping empty entries.
    pub fn set_profile_override(&mut self, game: &str, field: ProfileField, value: Option<bool>) {
        let Some(key) = Self::profile_key_for_game(game) else {
            return;
        };
        if let Some(value) = value {
            let profile = self.profiles.entry(key).or_default();
            match field {
                ProfileField::HighPerfPower => profile.enable_high_perf_power = Some(value),
                ProfileField::GameMode => profile.enable_game_mode = Some(value),
                ProfileField::HighPriority => profile.set_high_priority = Some(value),
            }
        } else if let Some(profile) = self.profiles.get_mut(&key) {
            match field {
                ProfileField::HighPerfPower => profile.enable_high_perf_power = None,
                ProfileField::GameMode => profile.enable_game_mode = None,
                ProfileField::HighPriority => profile.set_high_priority = None,
            }
        }
        self.prune_empty_profiles();
    }

    pub fn clear_profile(&mut self, game: &str) {
        if let Some(key) = Self::profile_key_for_game(game) {
            self.profiles.remove(&key);
        }
        self.prune_empty_profiles();
    }

    pub fn prune_empty_profiles(&mut self) {
        self.profiles.retain(|_, profile| !profile.is_empty());
    }
}

/// Copy `path` to the first unused sibling `.bak` name so earlier backups
/// are never overwritten. A missing source file yields `Ok(None)`.
fn copy_to_new_backup(path: &Path) -> Result<Option<PathBuf>, String> {
    const MAX_BACKUP_ATTEMPTS: u32 = 1_000;
    let name = path
        .file_name()
        .ok_or_else(|| format!("无法备份配置文件（{}）：路径缺少文件名", path.display()))?;
    let mut source = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "无法读取原配置文件（{}）：{}",
                path.display(),
                error
            ))
        }
    };
    for attempt in 0..MAX_BACKUP_ATTEMPTS {
        let mut backup_name = name.to_os_string();
        backup_name.push(".bak");
        if attempt > 0 {
            backup_name.push(format!(".{attempt}"));
        }
        let backup_path = path.with_file_name(backup_name);
        let mut destination = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "无法创建配置备份（{}）：{}",
                    backup_path.display(),
                    error
                ))
            }
        };
        let copied =
            std::io::copy(&mut source, &mut destination).and_then(|_| destination.sync_all());
        if let Err(error) = copied {
            // Close the destination handle before unlinking; Windows refuses to
            // delete a file that is still open in this process.
            drop(destination);
            let _ = std::fs::remove_file(&backup_path);
            return Err(format!(
                "无法写入配置备份（{}）：{}",
                backup_path.display(),
                error
            ));
        }
        return Ok(Some(backup_path));
    }
    Err(format!(
        "无法创建配置备份（{}）：备份文件名已用尽",
        path.display()
    ))
}

/// Keep the previous config intact until the complete new file is flushed.
/// A sibling temporary file keeps the replacement on the same filesystem;
/// std::fs::rename replaces an existing file on both Windows and Unix.
pub(crate) fn atomic_write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    atomic_write_with(path, |file| file.write_all(content))
}

fn atomic_write_with(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "配置文件名不能为空")
    })?;
    // create_new never truncates a stale temporary file or another instance's
    // save. Retry collisions, but fail clearly rather than looping forever.
    let (mut file, temporary) = (0..100)
        .find_map(|_| {
            let mut temporary_name = name.to_os_string();
            temporary_name.push(format!(
                ".{}.{}.tmp",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            let temporary = path.with_file_name(temporary_name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
            {
                Ok(file) => Some(Ok((file, temporary))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        })
        .unwrap_or_else(|| {
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "无法创建唯一的临时配置文件",
            ))
        })?;
    let result = write(&mut file).and_then(|_| file.sync_all());
    // Windows replacement must not leave this process's temporary handle open.
    drop(file);
    let result = result.and_then(|_| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_directory(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn atomic_save_creates_and_replaces_config_in_unicode_directory() {
        let directory = temp_directory("配置保存");
        let path = directory.join("config.toml");
        let mut config = AppConfig::default();
        config.save_to(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path).unwrap(), config);
        config.select_competitive_game("League of Legends.exe");
        config.save_to(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path).unwrap(), config);
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn interrupted_write_keeps_previous_config_and_removes_temporary_file() {
        let directory = temp_directory("failed-write");
        let path = directory.join("config.toml");
        let original = b"previous valid config";
        std::fs::write(&path, original).unwrap();
        let result = atomic_write_with(&path, |file| {
            file.write_all(b"incomplete replacement")?;
            Err(std::io::Error::other("simulated disk failure"))
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_replacement_preserves_destination_and_cleans_temporary_file() {
        let directory = temp_directory("failed-replace");
        let path = directory.join("config.toml");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("keep"), b"original").unwrap();
        assert!(atomic_write(&path, b"new config").is_err());
        assert_eq!(std::fs::read(path.join("keep")).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn first_run_does_not_manipulate_processes() {
        let config = AppConfig::default();
        assert!(!config.kill_background_processes);
        assert!(!config.clean_memory);
        assert!(!config.set_high_priority);
        assert!(config.blacklist.is_empty());
    }

    #[test]
    fn partial_config_inherits_safe_defaults() {
        let config: AppConfig = toml::from_str("selected_game = 'crossfire.exe'").unwrap();
        assert_eq!(config.selected_game.as_deref(), Some("crossfire.exe"));
        assert!(!config.clean_memory);
        assert!(!config.kill_background_processes);
    }

    #[test]
    fn competitive_preset_disables_legacy_process_options_but_keeps_priority_choice() {
        let mut config = AppConfig {
            kill_background_processes: true,
            clean_memory: true,
            set_high_priority: true,
            ..Default::default()
        };
        config.select_competitive_game("VALORANT-Win64-Shipping.exe");
        assert!(!config.kill_background_processes);
        assert!(!config.clean_memory);
        assert!(config.set_high_priority);
    }

    #[test]
    fn config_round_trip_keeps_settings() {
        let mut config = AppConfig::default();
        config.select_competitive_game("League of Legends.exe");
        let saved = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<AppConfig>(&saved).unwrap(), config);
    }

    #[test]
    fn ui_theme_defaults_for_older_configs_and_round_trips_every_theme() {
        let legacy: AppConfig = toml::from_str("selected_game = 'crossfire.exe'").unwrap();
        assert_eq!(legacy.ui_theme, UiTheme::LiquidGlassDark);

        let mut config = AppConfig::default();
        assert_eq!(config.ui_theme, UiTheme::LiquidGlassDark);
        for theme in UiTheme::ALL {
            config.ui_theme = theme;
            let saved = toml::to_string_pretty(&config).unwrap();
            assert_eq!(toml::from_str::<AppConfig>(&saved).unwrap().ui_theme, theme);
        }

        for (alias, expected) in [
            ("AntDesignLight", UiTheme::PureWhite),
            ("ShadcnDark", UiTheme::PureWhite),
            ("FluentDark", UiTheme::PureBlack),
            ("CatppuccinMocha", UiTheme::PureBlack),
            ("LinearDark", UiTheme::PureBlack),
            ("GitHubDark", UiTheme::PureBlack),
        ] {
            let migrated: AppConfig = toml::from_str(&format!("ui_theme = '{alias}'"))
                .unwrap_or_else(|_| panic!("legacy theme alias {alias} should deserialize"));
            assert_eq!(
                migrated.ui_theme, expected,
                "legacy theme alias {alias} should map to the replacement theme"
            );
        }
    }

    #[test]
    fn competitive_preset_never_overwrites_gpu_game_path() {
        let mut config = AppConfig {
            gpu_game_exe_path: Some("D:\\Games\\valorant.exe".to_string()),
            ..Default::default()
        };
        for preset in [
            "VALORANT-Win64-Shipping.exe",
            "League of Legends.exe",
            "crossfire.exe",
        ] {
            config.select_competitive_game(preset);
            assert_eq!(
                config.gpu_game_exe_path.as_deref(),
                Some("D:\\Games\\valorant.exe")
            );
        }
    }

    #[test]
    fn legacy_selected_game_path_migrates_to_gpu_path() {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-gpu-migration-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, "selected_game = 'D:\\Games\\valorant.exe'\n").unwrap();
        let config = AppConfig::load_from(&path).unwrap();
        assert_eq!(
            config.selected_game.as_deref(),
            Some("D:\\Games\\valorant.exe")
        );
        assert_eq!(
            config.gpu_game_exe_path.as_deref(),
            Some("D:\\Games\\valorant.exe")
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "selected_game = 'D:\\Games\\valorant.exe'\n"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn preset_filename_is_not_migrated_to_gpu_path() {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-gpu-migration-preset-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, "selected_game = 'crossfire.exe'\n").unwrap();
        let config = AppConfig::load_from(&path).unwrap();
        assert!(config.gpu_game_exe_path.is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_with_backup_preserves_malformed_config_and_existing_backups() {
        let directory = temp_directory("backup-malformed");
        let path = directory.join("config.toml");
        let malformed = "this is not toml";
        std::fs::write(&path, malformed).unwrap();
        let existing_backup = directory.join("config.toml.bak");
        std::fs::write(&existing_backup, "older backup").unwrap();

        let mut config = AppConfig::default();
        config.select_competitive_game("League of Legends.exe");
        let backup = config.save_with_backup_to(&path).unwrap().unwrap();
        assert_eq!(backup, directory.join("config.toml.bak.1"));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), malformed);
        assert_eq!(
            std::fs::read_to_string(&existing_backup).unwrap(),
            "older backup"
        );
        assert_eq!(AppConfig::load_from(&path).unwrap(), config);
        assert!(AppConfig::load_from(&backup).is_err());
        std::fs::remove_dir_all(directory).unwrap();

        let fresh_directory = temp_directory("backup-fresh");
        let fresh_path = fresh_directory.join("config.toml");
        assert!(config.save_with_backup_to(&fresh_path).unwrap().is_none());
        assert_eq!(AppConfig::load_from(&fresh_path).unwrap(), config);
        assert_eq!(std::fs::read_dir(&fresh_directory).unwrap().count(), 1);
        std::fs::remove_dir_all(fresh_directory).unwrap();
    }

    #[test]
    fn malformed_config_is_not_overwritten() {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-invalid-config-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, "this is not toml").unwrap();
        assert!(AppConfig::load_from(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "this is not toml");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn legacy_config_does_not_silently_enable_process_manipulation() {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-legacy-config-{}.toml",
            std::process::id()
        ));
        let old = "selected_game = 'crossfire.exe'\nblacklist = ['OneDrive.exe']\nkill_background_processes = true\nclean_memory = true\nset_high_priority = true\n";
        std::fs::write(&path, old).unwrap();
        let config = AppConfig::load_from(&path).unwrap();
        assert!(!config.kill_background_processes);
        assert!(!config.clean_memory);
        assert!(!config.set_high_priority);
        assert_eq!(config.selected_game.as_deref(), Some("crossfire.exe"));
        assert!(config.blacklist.contains("OneDrive.exe"));
        assert_eq!(config.config_version, CONFIG_VERSION);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn profiles_default_empty_and_round_trip() {
        let mut config = AppConfig::default();
        assert!(config.profiles.is_empty());
        config.selected_game = Some("VALORANT-Win64-Shipping.exe".to_string());
        config.set_profile_override(
            "VALORANT-Win64-Shipping.exe",
            ProfileField::HighPriority,
            Some(true),
        );
        config.set_profile_override("custom.exe", ProfileField::GameMode, Some(false));
        let saved = toml::to_string_pretty(&config).unwrap();
        let loaded: AppConfig = toml::from_str(&saved).unwrap();
        assert_eq!(loaded, config);
        assert_eq!(loaded.profiles["valorant"].set_high_priority, Some(true));
        assert_eq!(loaded.profiles["custom.exe"].enable_game_mode, Some(false));
    }

    #[test]
    fn older_config_without_profiles_loads_with_safe_defaults() {
        let parsed: AppConfig = toml::from_str("selected_game = 'crossfire.exe'").unwrap();
        assert!(parsed.profiles.is_empty());

        let directory = temp_directory("no-profiles");
        let path = directory.join("config.toml");
        std::fs::write(
            &path,
            "config_version = 2\nselected_game = 'crossfire.exe'\n",
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert!(loaded.profiles.is_empty());
        assert_eq!(loaded.selected_game.as_deref(), Some("crossfire.exe"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn v2_config_preserves_process_and_priority_options() {
        let directory = temp_directory("v2-options");
        let path = directory.join("config.toml");
        std::fs::write(
            &path,
            "config_version = 2\nkill_background_processes = true\nset_high_priority = true\n",
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.config_version, 2);
        assert!(loaded.kill_background_processes);
        assert!(loaded.set_high_priority);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn profile_keys_use_preset_ids_and_normalized_basenames() {
        assert_eq!(
            AppConfig::profile_key_for_game("VALORANT-Win64-Shipping.exe").as_deref(),
            Some("valorant")
        );
        assert_eq!(
            AppConfig::profile_key_for_game(r"D:\Riot\League of Legends.exe").as_deref(),
            Some("lol")
        );
        assert_eq!(
            AppConfig::profile_key_for_game("crossfire_x64.exe").as_deref(),
            Some("crossfire")
        );
        assert_eq!(
            AppConfig::profile_key_for_game("NZMClient.exe").as_deref(),
            Some("nzm")
        );
        assert_eq!(
            AppConfig::profile_key_for_game("CS2.exe").as_deref(),
            Some("cs2")
        );
        assert_eq!(
            AppConfig::profile_key_for_game(r#" "E:\Games\My Game.EXE" "#).as_deref(),
            Some("my game.exe")
        );
        assert_eq!(
            AppConfig::profile_key_for_game("BareGame.exe").as_deref(),
            Some("baregame.exe")
        );
        assert_eq!(AppConfig::profile_key_for_game("  "), None);
        assert_eq!(AppConfig::profile_key_for_game("\"\""), None);
    }

    #[test]
    fn effective_boost_config_applies_profile_overrides_without_mutating_globals() {
        let mut config = AppConfig {
            selected_game: Some("League of Legends.exe".to_string()),
            enable_high_perf_power: true,
            enable_game_mode: false,
            set_high_priority: false,
            ..Default::default()
        };
        assert_eq!(config.active_profile_key().as_deref(), Some("lol"));
        assert!(config.profile_for_selected().is_none());
        assert!(config.effective_high_perf_power());
        assert!(!config.effective_game_mode());
        assert!(!config.effective_high_priority());

        config.set_profile_override(
            "League of Legends.exe",
            ProfileField::HighPerfPower,
            Some(false),
        );
        config.set_profile_override(
            "League of Legends.exe",
            ProfileField::HighPriority,
            Some(true),
        );

        let effective = config.effective_boost_config();
        assert!(!effective.enable_high_perf_power);
        assert!(!effective.enable_game_mode);
        assert!(effective.set_high_priority);
        assert!(effective.has_custom_profile("League of Legends.exe"));
        assert!(!effective.has_custom_profile("VALORANT-Win64-Shipping.exe"));
        assert!(config.enable_high_perf_power);
        assert!(!config.set_high_priority);
    }

    #[test]
    fn clearing_overrides_prunes_empty_profiles_and_keeps_other_games() {
        let mut config = AppConfig::default();
        config.set_profile_override("cs2.exe", ProfileField::GameMode, Some(true));
        config.set_profile_override("cs2.exe", ProfileField::HighPriority, Some(true));
        config.set_profile_override("crossfire.exe", ProfileField::HighPerfPower, Some(false));
        assert_eq!(config.profiles.len(), 2);

        config.set_profile_override("cs2.exe", ProfileField::GameMode, None);
        assert!(config.profiles.contains_key("cs2"));
        config.set_profile_override("cs2.exe", ProfileField::HighPriority, None);
        assert!(!config.profiles.contains_key("cs2"));
        assert!(config.profiles.contains_key("crossfire"));

        config.clear_profile("crossfire.exe");
        assert!(config.profiles.is_empty());
    }

    #[test]
    fn select_game_preserves_cleanup_options_and_profiles() {
        let mut config = AppConfig {
            kill_background_processes: true,
            clean_memory: true,
            set_high_priority: true,
            ..Default::default()
        };
        config.set_profile_override("custom.exe", ProfileField::GameMode, Some(false));
        config.select_game(r"D:\Games\Custom Game.exe");
        assert_eq!(
            config.selected_game.as_deref(),
            Some(r"D:\Games\Custom Game.exe")
        );
        assert!(config.kill_background_processes);
        assert!(config.clean_memory);
        assert!(config.set_high_priority);
        assert_eq!(config.profiles.len(), 1);
        assert!(config.has_custom_profile("custom.exe"));
    }

    #[test]
    fn select_competitive_game_resets_cleanup_but_select_game_does_not() {
        let mut config = AppConfig {
            kill_background_processes: true,
            clean_memory: true,
            set_high_priority: false,
            ..Default::default()
        };
        config.select_game("custom.exe");
        assert!(config.kill_background_processes);
        assert!(config.clean_memory);
        config.select_competitive_game("crossfire.exe");
        assert_eq!(config.selected_game.as_deref(), Some("crossfire.exe"));
        assert!(!config.kill_background_processes);
        assert!(!config.clean_memory);
    }

    #[test]
    fn select_competitive_game_does_not_wipe_profiles() {
        let mut config = AppConfig::default();
        config.set_profile_override("crossfire.exe", ProfileField::GameMode, Some(false));
        config.select_competitive_game("VALORANT-Win64-Shipping.exe");
        assert_eq!(config.profiles.len(), 1);
        assert!(!config.has_custom_profile("VALORANT-Win64-Shipping.exe"));
        config.select_competitive_game("crossfire.exe");
        assert!(config.has_custom_profile("crossfire.exe"));
    }
}

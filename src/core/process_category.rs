use crate::app::ProcessInfo;
use crate::core::process_manager;

/// A user-friendly category of processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Browser,
    Chat,
    Office,
    CloudSync,
    Updater,
    Media,
    GameLauncher,
    Developer,
    System,
    Other,
}

impl Category {
    /// Return the Chinese display name for this category, used in the process
    /// management UI as the heading for grouped process lists.
    pub fn display_name(&self) -> &'static str {
        match self {
            Category::Browser => "浏览器",
            Category::Chat => "聊天 / 通讯",
            Category::Office => "办公软件",
            Category::CloudSync => "网盘 / 同步",
            Category::Updater => "后台更新程序",
            Category::Media => "音乐 / 视频",
            Category::GameLauncher => "游戏与平台",
            Category::Developer => "开发与工具",
            Category::System => "系统进程",
            Category::Other => "其他程序",
        }
    }
}

impl Category {
    /// Short marker used by the category overview cards.
    pub fn marker(&self) -> &'static str {
        match self {
            Category::Browser => "WEB",
            Category::Chat => "IM",
            Category::Office => "DOC",
            Category::CloudSync => "SYNC",
            Category::Updater => "UPD",
            Category::Media => "PLAY",
            Category::GameLauncher => "GAME",
            Category::Developer => "DEV",
            Category::System => "SYS",
            Category::Other => "APP",
        }
    }
}

/// Classify a process by its executable name.
pub fn classify(name: &str) -> Category {
    let n = process_manager::normalize_exe_name(name);

    if process_manager::is_protected_system_process(&n) {
        return Category::System;
    }

    // Windows and driver background daemons
    const SYSTEM_DAEMONS: &[&str] = &[
        "nvcontainer.exe",
        "nvdisplay.container.exe",
        "nvidia share.exe",
        "nvidia overlay.exe",
        "wmiprvse.exe",
        "searchindexer.exe",
        "searchapp.exe",
        "phoneexperiencehost.exe",
        "widgetservice.exe",
        "widgets.exe",
        "gamebarpresencewriter.exe",
        "gamingservices.exe",
        "gamingservicesnet.exe",
        "rtkauduservice64.exe",
        "igfxem.exe",
        "igfxhk.exe",
        "smartscreen.exe",
        "backgroundtaskhost.exe",
        "lockapp.exe",
        "compkgsrv.exe",
        "msdtc.exe",
        "vmmem",
        "vmmem.exe",
        "wslservice.exe",
        "dashost.exe",
        "lsaiso.exe",
        "unsecapp.exe",
        "dllhost.exe",
    ];
    if SYSTEM_DAEMONS.contains(&n.as_str()) {
        return Category::System;
    }

    // Browsers
    const BROWSERS: &[&str] = &[
        "chrome.exe",
        "msedge.exe",
        "msedgewebview2.exe",
        "firefox.exe",
        "opera.exe",
        "brave.exe",
        "iexplore.exe",
        "360se.exe",
        "360chrome.exe",
        "qqbrowser.exe",
        "sogouexplorer.exe",
        "ucbrowser.exe",
        "vivaldi.exe",
    ];
    if BROWSERS.contains(&n.as_str()) {
        return Category::Browser;
    }

    // Chat / communication
    const CHAT: &[&str] = &[
        "wechat.exe",
        "weixin.exe",
        "wechatapp.exe",
        "wechatappex.exe",
        "qq.exe",
        "qqex.exe",
        "tim.exe",
        "discord.exe",
        "telegram.exe",
        "dingtalk.exe",
        "feishu.exe",
        "lark.exe",
        "slack.exe",
        "skype.exe",
        "skypeapp.exe",
        "ms-teams.exe",
        "teams.exe",
        "whatsapp.exe",
    ];
    if CHAT.contains(&n.as_str()) {
        return Category::Chat;
    }

    // Office
    const OFFICE: &[&str] = &[
        "winword.exe",
        "excel.exe",
        "powerpnt.exe",
        "outlook.exe",
        "wps.exe",
        "et.exe",
        "wpp.exe",
        "wpscloudsvr.exe",
        "wpscenter.exe",
        "onenote.exe",
        "acrobat.exe",
        "acrord32.exe",
        "pdfreader.exe",
    ];
    if OFFICE.contains(&n.as_str()) {
        return Category::Office;
    }

    // Cloud sync
    const CLOUD: &[&str] = &[
        "onedrive.exe",
        "dropbox.exe",
        "googledrivefs.exe",
        "baidunetdisk.exe",
        "baidunetdiskhost.exe",
        "weiyun.exe",
        "nutstore.exe",
        "icloudservices.exe",
        "icloud.exe",
        "megasync.exe",
        "syncthing.exe",
    ];
    if CLOUD.contains(&n.as_str()) {
        return Category::CloudSync;
    }

    // Updaters
    const UPDATERS: &[&str] = &[
        "googleupdate.exe",
        "microsoftedgeupdate.exe",
        "adobearm.exe",
        "adobeupdateservice.exe",
        "agsservice.exe",
        "jusched.exe",
        "softwareupdate.exe",
        "updater.exe",
        "update.exe",
        "su.exe",
        "tencentdl.exe",
        "qqpcrtp.exe",
        "360tray.exe",
        "360safe.exe",
    ];
    if UPDATERS.contains(&n.as_str()) {
        return Category::Updater;
    }

    // Media
    const MEDIA: &[&str] = &[
        "spotify.exe",
        "cloudmusic.exe",
        "qqmusic.exe",
        "kugou.exe",
        "kwmusic.exe",
        "potplayer.exe",
        "potplayermini64.exe",
        "vlc.exe",
        "iqiyi.exe",
        "qiyiclient.exe",
        "youku.exe",
        "bilibili.exe",
        "itunes.exe",
        "foobar2000.exe",
    ];
    if MEDIA.contains(&n.as_str()) {
        return Category::Media;
    }

    // Game launchers, competitive games and platform support processes
    const LAUNCHERS: &[&str] = &[
        "steam.exe",
        "steamwebhelper.exe",
        "epicgameslauncher.exe",
        "battle.net.exe",
        "origin.exe",
        "eadesktop.exe",
        "uplay.exe",
        "ubisoftconnect.exe",
        "gog.exe",
        "galaxyclient.exe",
        "wegame.exe",
        "wegamehelper.exe",
        "wegameservice.exe",
        "tgp_daemon.exe",
        "riotclientservices.exe",
        "riotclientux.exe",
        "riotclientuxrender.exe",
        "vgc.exe",
        "vgtray.exe",
        "ace-service.exe",
        "ace-guard.exe",
        "sguard64.exe",
        "sguard32.exe",
        "qqgame.exe",
        "qqgametempest.exe",
    ];
    if process_manager::is_competitive_game_process(&n) || LAUNCHERS.contains(&n.as_str()) {
        return Category::GameLauncher;
    }

    // Developer tools and terminals
    const DEVELOPER: &[&str] = &[
        "code.exe",
        "node.exe",
        "cargo.exe",
        "rustc.exe",
        "git.exe",
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "windowsterminal.exe",
        "python.exe",
        "devenv.exe",
        "idea64.exe",
        "docker.exe",
    ];
    if DEVELOPER.contains(&n.as_str()) {
        return Category::Developer;
    }

    Category::Other
}

/// Aggregated info for one category.
pub struct CategoryGroup {
    pub category: Category,
    pub process_count: usize,
    pub total_memory_mb: u64,
    pub total_cpu: f32,
    pub process_names: Vec<String>,
    pub closeable_count: usize,
    pub top_process_names: Vec<String>,
}

struct GroupAccumulator {
    group: CategoryGroup,
    memory_by_name: std::collections::HashMap<String, (String, u64)>,
}

/// Group the current process list into categories, sorted by memory usage.
pub fn group_processes(
    processes: &[ProcessInfo],
    config: &crate::config::AppConfig,
) -> Vec<CategoryGroup> {
    use std::collections::HashMap;

    let mut map: HashMap<Category, GroupAccumulator> = HashMap::new();

    for p in processes {
        let cat = classify(&p.name);
        let entry = map.entry(cat).or_insert_with(|| GroupAccumulator {
            group: CategoryGroup {
                category: cat,
                process_count: 0,
                total_memory_mb: 0,
                total_cpu: 0.0,
                process_names: Vec::new(),
                closeable_count: 0,
                top_process_names: Vec::new(),
            },
            memory_by_name: HashMap::new(),
        });
        let group = &mut entry.group;
        group.process_count += 1;
        group.total_memory_mb += p.memory_mb;
        group.total_cpu += p.cpu_usage;
        if !group.process_names.contains(&p.name) {
            group.process_names.push(p.name.clone());
        }
        if cat != Category::System && p.can_close(config) {
            group.closeable_count += 1;
        }
        let memory = entry
            .memory_by_name
            .entry(p.name.to_lowercase())
            .or_insert_with(|| (p.name.clone(), 0));
        memory.1 = memory.1.saturating_add(p.memory_mb);
    }

    let mut groups: Vec<CategoryGroup> = map
        .into_values()
        .map(|mut accumulator| {
            let mut names: Vec<(String, u64)> = accumulator.memory_by_name.into_values().collect();
            names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            accumulator.group.top_process_names =
                names.into_iter().take(3).map(|(name, _)| name).collect();
            accumulator.group
        })
        .collect();
    // System last, then by memory descending
    groups.sort_by(|a, b| {
        match (
            a.category == Category::System,
            b.category == Category::System,
        ) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => b.total_memory_mb.cmp(&a.total_memory_mb),
        }
    });
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(name: &str, pid: u32, memory_mb: u64) -> ProcessInfo {
        ProcessInfo {
            name: name.to_string(),
            pid,
            start_time: 0,
            cpu_usage: 0.0,
            memory_mb,
            is_whitelisted: false,
            is_blacklisted: false,
            is_protected: false,
            parent_pid: None,
            exe_path: None,
            disk_read_kib_s: 0.0,
            disk_write_kib_s: 0.0,
        }
    }

    #[test]
    fn developer_tools_and_terminals_have_their_own_category() {
        for name in [
            "Code.exe",
            "node.exe",
            "cargo.exe",
            "powershell.exe",
            "WindowsTerminal.exe",
            "python.exe",
        ] {
            assert_eq!(classify(name), Category::Developer, "{name}");
        }
        assert_eq!(Category::Developer.display_name(), "开发与工具");
        assert_eq!(Category::Developer.marker(), "DEV");
    }

    #[test]
    fn competitive_games_and_support_processes_group_as_game_platform() {
        for name in [
            "VALORANT-Win64-Shipping.exe",
            "League of Legends.exe",
            "crossfire.exe",
            "NZMClient.exe",
            "WeGameHelper.exe",
            "vgc.exe",
            "ACE-Guard.exe",
            "sguard64.exe",
            "riotclientux.exe",
        ] {
            assert_eq!(classify(name), Category::GameLauncher, "{name}");
        }
    }

    #[test]
    fn common_windows_and_driver_daemons_group_under_system() {
        for name in [
            "nvcontainer.exe",
            "NVIDIA Share.exe",
            "SearchIndexer.exe",
            "GameBarPresenceWriter.exe",
            "rtkauduservice64.exe",
            "vmmem",
            "dllhost.exe",
        ] {
            assert_eq!(classify(name), Category::System, "{name}");
        }
    }

    #[test]
    fn groups_report_closeable_count_and_top_memory_names() {
        let mut config = crate::config::AppConfig::default();
        config.whitelist.clear();
        config.whitelist.insert("opera.exe".to_string());
        let mut whitelisted = process("opera.exe", 20, 20);
        whitelisted.is_whitelisted = true;
        let mut protected = process("brave.exe", 15, 30);
        protected.is_protected = true;
        let processes = vec![
            process("chrome.exe", 10, 300),
            process("chrome.exe", 11, 120),
            whitelisted,
            process("firefox.exe", 12, 250),
            process("msedge.exe", 13, 80),
            process("brave.exe", 14, 40),
            protected,
        ];
        let groups = group_processes(&processes, &config);
        let browsers = groups
            .iter()
            .find(|group| group.category == Category::Browser)
            .unwrap();
        assert_eq!(browsers.process_count, 7);
        // Both chrome.exe instances, firefox.exe, msedge.exe and the unlisted
        // brave.exe are closeable; the whitelisted and protected ones are not.
        assert_eq!(browsers.closeable_count, 5);
        assert_eq!(
            browsers.top_process_names,
            ["chrome.exe", "firefox.exe", "msedge.exe"]
        );
    }
}

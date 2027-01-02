#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn detect_os(raw: &str) -> Option<HostOs> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("macos")
        || raw.eq_ignore_ascii_case("darwin")
        || raw.eq_ignore_ascii_case("mac")
    {
        Some(HostOs::Macos)
    } else if raw.eq_ignore_ascii_case("linux") {
        Some(HostOs::Linux)
    } else if raw.eq_ignore_ascii_case("windows")
        || raw.eq_ignore_ascii_case("win32")
        || raw.eq_ignore_ascii_case("win")
    {
        Some(HostOs::Windows)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Control {
    DarkMode,
    Appearance,
    Wifi,
    Bluetooth,
    Mute,
    Volume,
    MicMute,
    DoNotDisturb,
    MediaPlayPause,
    MediaNextTrack,
    MediaPreviousTrack,
    DockAutoHide,
    DockPosition,
    HiddenFiles,
    FileExtensions,
    DesktopIcons,
    KeepAwake,
}

impl Control {
    pub(crate) const ALL: [Self; 17] = [
        Self::DarkMode,
        Self::Appearance,
        Self::Wifi,
        Self::Bluetooth,
        Self::Mute,
        Self::Volume,
        Self::MicMute,
        Self::DoNotDisturb,
        Self::MediaPlayPause,
        Self::MediaNextTrack,
        Self::MediaPreviousTrack,
        Self::DockAutoHide,
        Self::DockPosition,
        Self::HiddenFiles,
        Self::FileExtensions,
        Self::DesktopIcons,
        Self::KeepAwake,
    ];

    pub(crate) fn supported_on(self, os: HostOs) -> bool {
        match os {
            HostOs::Macos => !matches!(self, Self::Bluetooth),
            HostOs::Linux => matches!(
                self,
                Self::DarkMode
                    | Self::Appearance
                    | Self::Wifi
                    | Self::Bluetooth
                    | Self::Mute
                    | Self::Volume
                    | Self::MicMute
                    | Self::DoNotDisturb
                    | Self::MediaPlayPause
                    | Self::MediaNextTrack
                    | Self::MediaPreviousTrack
                    | Self::HiddenFiles
                    | Self::KeepAwake
            ),
            HostOs::Windows => !matches!(self, Self::DockAutoHide | Self::DockPosition),
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::DarkMode => "direct:dark-mode",
            Self::Appearance => "direct:appearance",
            Self::Wifi => "direct:wifi",
            Self::Bluetooth => "direct:bluetooth",
            Self::Mute => "direct:mute",
            Self::Volume => "direct:volume",
            Self::MicMute => "direct:mic-mute",
            Self::DoNotDisturb => "direct:do-not-disturb",
            Self::MediaPlayPause => "direct:media-play-pause",
            Self::MediaNextTrack => "direct:media-next",
            Self::MediaPreviousTrack => "direct:media-previous",
            Self::DockAutoHide => "direct:dock-autohide",
            Self::DockPosition => "direct:dock-position",
            Self::HiddenFiles => "direct:finder-hidden-files",
            Self::FileExtensions => "direct:finder-file-extensions",
            Self::DesktopIcons => "direct:finder-desktop-icons",
            Self::KeepAwake => "direct:keep-awake",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::DarkMode => "Dark Mode",
            Self::Appearance => "Appearance",
            Self::Wifi => "Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Mute => "Mute Sound",
            Self::Volume => "Output Volume",
            Self::MicMute => "Mute Microphone",
            Self::DoNotDisturb => "Do Not Disturb",
            Self::MediaPlayPause => "Play / Pause Media",
            Self::MediaNextTrack => "Next Track",
            Self::MediaPreviousTrack => "Previous Track",
            Self::DockAutoHide => "Dock Auto-Hide",
            Self::DockPosition => "Dock Position",
            Self::HiddenFiles => "Show Hidden Files",
            Self::FileExtensions => "Show File Extensions",
            Self::DesktopIcons => "Show Desktop Icons",
            Self::KeepAwake => "Keep Awake",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::DarkMode | Self::Appearance => "theme",
            Self::Wifi => "wifi",
            Self::Bluetooth => "network",
            Self::Mute
            | Self::Volume
            | Self::MicMute
            | Self::MediaPlayPause
            | Self::MediaNextTrack
            | Self::MediaPreviousTrack => "sound",
            Self::DoNotDisturb => "sleep",
            Self::DockAutoHide | Self::DockPosition => "dock",
            Self::HiddenFiles | Self::FileExtensions | Self::DesktopIcons => "finder",
            Self::KeepAwake => "power",
        }
    }
}

const KEYWORDS: &[(Control, &str)] = &[
    (Control::DarkMode, "dark mode"),
    (Control::DarkMode, "dark"),
    (Control::DarkMode, "深色模式"),
    (Control::DarkMode, "深色"),
    (Control::Appearance, "appearance"),
    (Control::Appearance, "theme"),
    (Control::Appearance, "light"),
    (Control::Appearance, "dark"),
    (Control::Appearance, "auto"),
    (Control::Appearance, "外观"),
    (Control::Appearance, "浅色"),
    (Control::Appearance, "深色"),
    (Control::Appearance, "自动"),
    (Control::Wifi, "wi-fi"),
    (Control::Wifi, "wifi"),
    (Control::Wifi, "无线网络"),
    (Control::Bluetooth, "bluetooth"),
    (Control::Bluetooth, "蓝牙"),
    (Control::Mute, "mute"),
    (Control::Mute, "静音"),
    (Control::Volume, "volume"),
    (Control::Volume, "音量"),
    (Control::MicMute, "mic mute"),
    (Control::MicMute, "mute mic"),
    (Control::MicMute, "microphone"),
    (Control::MicMute, "mic"),
    (Control::MicMute, "mute"),
    (Control::MicMute, "麦克风"),
    (Control::MicMute, "闭麦"),
    (Control::MicMute, "麦克风静音"),
    (Control::DoNotDisturb, "do not disturb"),
    (Control::DoNotDisturb, "dnd"),
    (Control::DoNotDisturb, "focus mode"),
    (Control::DoNotDisturb, "focus"),
    (Control::DoNotDisturb, "quiet hours"),
    (Control::DoNotDisturb, "勿扰"),
    (Control::DoNotDisturb, "勿扰模式"),
    (Control::DoNotDisturb, "专注模式"),
    (Control::MediaPlayPause, "play pause"),
    (Control::MediaPlayPause, "play/pause"),
    (Control::MediaPlayPause, "play"),
    (Control::MediaPlayPause, "pause"),
    (Control::MediaPlayPause, "media"),
    (Control::MediaPlayPause, "playback"),
    (Control::MediaPlayPause, "播放"),
    (Control::MediaPlayPause, "暂停"),
    (Control::MediaPlayPause, "媒体"),
    (Control::MediaNextTrack, "next track"),
    (Control::MediaNextTrack, "next song"),
    (Control::MediaNextTrack, "skip track"),
    (Control::MediaNextTrack, "media"),
    (Control::MediaNextTrack, "下一首"),
    (Control::MediaNextTrack, "下一曲"),
    (Control::MediaPreviousTrack, "previous track"),
    (Control::MediaPreviousTrack, "prev track"),
    (Control::MediaPreviousTrack, "previous song"),
    (Control::MediaPreviousTrack, "media"),
    (Control::MediaPreviousTrack, "上一首"),
    (Control::MediaPreviousTrack, "上一曲"),
    (Control::DockAutoHide, "auto-hide"),
    (Control::DockAutoHide, "autohide"),
    (Control::DockAutoHide, "dock"),
    (Control::DockAutoHide, "程序坞"),
    (Control::DockPosition, "dock position"),
    (Control::DockPosition, "dock"),
    (Control::DockPosition, "程序坞"),
    (Control::HiddenFiles, "hidden files"),
    (Control::HiddenFiles, "show hidden"),
    (Control::HiddenFiles, "隐藏文件"),
    (Control::FileExtensions, "file extensions"),
    (Control::FileExtensions, "extensions"),
    (Control::FileExtensions, "扩展名"),
    (Control::DesktopIcons, "desktop icons"),
    (Control::DesktopIcons, "桌面图标"),
    (Control::KeepAwake, "keep awake"),
    (Control::KeepAwake, "keep-awake"),
    (Control::KeepAwake, "caffeinate"),
    (Control::KeepAwake, "防休眠"),
    (Control::KeepAwake, "保持唤醒"),
];

pub(crate) fn relevant_for_os(os: HostOs, query: &str, triggered: bool) -> Vec<Control> {
    let folded = query.trim().to_ascii_lowercase();
    let matched: Vec<Control> = Control::ALL
        .into_iter()
        .filter(|control| control.supported_on(os))
        .filter(|control| {
            KEYWORDS
                .iter()
                .any(|(candidate, surface)| candidate == control && hits(&folded, surface))
        })
        .collect();
    if !matched.is_empty() {
        return matched;
    }
    if triggered && query.trim().is_empty() {
        return Control::ALL
            .into_iter()
            .filter(|control| control.supported_on(os))
            .collect();
    }
    Vec::new()
}

fn hits(query: &str, surface: &str) -> bool {
    let surface = surface.trim();
    if surface.is_empty() {
        return false;
    }
    if !surface.is_ascii() {
        return query.contains(surface);
    }
    let sb = surface.as_bytes();
    let qb = query.as_bytes();
    if sb.len() > qb.len() {
        return false;
    }
    let mut offset = 0;
    while offset + sb.len() <= qb.len() {
        if qb[offset..offset + sb.len()].eq_ignore_ascii_case(sb) {
            let end = offset + sb.len();
            if before_boundary(query, offset) && after_boundary(query, end) {
                return true;
            }
        }
        offset += 1;
    }
    false
}

fn before_boundary(query: &str, index: usize) -> bool {
    let before = if index == 0 {
        None
    } else {
        query[..index].chars().next_back()
    };
    !word(before)
}

fn after_boundary(query: &str, index: usize) -> bool {
    !word(query[index..].chars().next())
}

fn word(ch: Option<char>) -> bool {
    ch.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

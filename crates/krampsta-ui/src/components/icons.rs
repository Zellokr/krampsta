//! Icons: the theme's own catalog (OpenCode's, as Rugents uses it) plus Krampsta's mark.

use rune::Icon;

pub use rune_theme_opencode::icons::{
    ARCHIVE, ARROW_LEFT, ARROW_RIGHT, ARROW_UP, BRANCH, BULLET_LIST as TIMELINE, CHECK, CHECKLIST, CHEVRON_DOWN,
    CHEVRON_RIGHT, CIRCLE_CHECK, CIRCLE_X, COMMENT, COPY, DASH, DOT_GRID as AGENTS, EYE, FILE_DOCUMENT as FILE,
    FILE_DOCUMENT as DOCS, FOLDER, GITHUB, GLOBE, GRADUATION_CAP as SKILL, INFO, MINUS, OUTLINE_BRAIN as BRAIN,
    OUTLINE_MAXIMIZE as MAXIMIZE, OUTLINE_UNDO as UNDO, OUTLINE_WORKTREE as WORKTREE, PENCIL_LINE as PENCIL, PLUS,
    REFRESH, REVIEW, SERVER as MACHINE, SETTINGS_GEAR as GEAR, SPEECH_BUBBLE as SESSION, SPLIT, STOP, TERMINAL,
    TERMINAL as TOOL, TRASH, WARNING, WINDOW_ANALYTICS as REPO_MAP, XMARK_SMALL as XMARK,
};

/// OpenAI's mark, for the ChatGPT account (24-point SVG, current colour).
pub static OPENAI: Icon = Icon {
    name: "krampsta-openai",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z"/>"#,
};

/// The Krampsta mark in one colour: the app icon's K (a bar and a chevron, `krampsta.svg`
/// scaled from 256 to 16 points) inside a rounded square (current colour).
pub static KRAMPSTA: Icon = Icon {
    name: "krampsta-mark",
    view: 16.0,
    body: r#"<rect x="1.5" y="1.5" width="13" height="13" rx="3.5" stroke="currentColor" stroke-width="1.3" fill="none"/><path d="M4.5 4h1.56v8H4.5z" fill="currentColor"/><path d="m5.88 7.94 3.94-3.94h2.19l-4.06 3.94 4.06 4.06h-2.19z" fill="currentColor"/>"#,
};

/// The app icon itself, in its own colours (`krampsta-app/krampsta.svg`): the dark tile, the
/// white bar and the mint chevron. Where the app shows its brand, as the taskbar does.
pub static KRAMPSTA_APP: Icon = Icon {
    name: "krampsta-app",
    view: 256.0,
    body: r##"<rect x="8" y="8" width="240" height="240" rx="52" fill="#12151d"/><rect x="12" y="12" width="232" height="232" rx="48" fill="none" stroke="#30384b" stroke-width="8"/><path d="M72 64h25v128H72z" fill="#f1f5ff"/><path d="m94 127 63-63h35l-65 63 65 65h-35z" fill="#79efd0"/>"##,
};

/// The theme's up arrow turned down (as it turns it left and right), for "go to the latest".
pub static ARROW_DOWN: Icon = Icon {
    name: "krampsta-arrow-down",
    view: 16.0,
    body: r#"<g transform="rotate(180 8 8)"><path d="M8 12.5V3.5M11.5 7L8 3.5L4.5 7" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/></g>"#,
};

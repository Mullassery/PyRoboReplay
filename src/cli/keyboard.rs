//! The keys that interactive replay handles.
//!
//! The help panel and `docs/KEYBOARD_SHORTCUTS.md` come from this list, and a
//! test in `replay_ui` checks it against the key handler.

/// Keys and what each does
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "Play or pause"),
    ("→ or n", "Next event"),
    ("← or p", "Previous event"),
    ("Home", "First event"),
    ("End", "Last event"),
    ("↑", "Faster, up to 4x"),
    ("↓", "Slower, down to 0.25x"),
    ("?", "Show or hide this help"),
    ("q or Esc", "Quit"),
];

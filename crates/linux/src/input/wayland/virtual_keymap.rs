use std::sync::OnceLock;

pub(crate) const KEYMAP_TEXT: &str = include_str!("../../../assets/xkb/keymap.xkb");
const KEYCODE_OFFSET: u32 = 8;
const PUNCTUATION: [(&str, char); 33] = [
    ("space", ' '),
    ("exclam", '!'),
    ("quotedbl", '"'),
    ("numbersign", '#'),
    ("dollar", '$'),
    ("percent", '%'),
    ("ampersand", '&'),
    ("apostrophe", '\''),
    ("parenleft", '('),
    ("parenright", ')'),
    ("asterisk", '*'),
    ("plus", '+'),
    ("comma", ','),
    ("minus", '-'),
    ("period", '.'),
    ("slash", '/'),
    ("colon", ':'),
    ("semicolon", ';'),
    ("less", '<'),
    ("equal", '='),
    ("greater", '>'),
    ("question", '?'),
    ("at", '@'),
    ("bracketleft", '['),
    ("backslash", '\\'),
    ("bracketright", ']'),
    ("asciicircum", '^'),
    ("underscore", '_'),
    ("grave", '`'),
    ("braceleft", '{'),
    ("bar", '|'),
    ("braceright", '}'),
    ("asciitilde", '~'),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModifierMask(pub(crate) u32);

impl ModifierMask {
    pub(crate) const NONE: Self = Self(0);
    pub(crate) const SHIFT: Self = Self(1);
    pub(crate) const CONTROL: Self = Self(4);
    pub(crate) const ALT: Self = Self(8);
    pub(crate) const SUPER: Self = Self(64);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub(crate) code: u32,
    pub(crate) modifiers: ModifierMask,
}

struct MapKey {
    code: u32,
    symbols: Vec<String>,
}

/// The keys of one xkb keymap text: the evdev code of each key and the symbols
/// of its first group by level. `single_group` is false when a key names more
/// than one group, which a layout switch could change under a sent key.
pub(crate) struct KeyTable {
    keys: Vec<MapKey>,
    single_group: bool,
}

pub(crate) fn embedded() -> &'static KeyTable {
    static TABLE: OnceLock<KeyTable> = OnceLock::new();
    TABLE.get_or_init(|| KeyTable::parse(KEYMAP_TEXT))
}

impl KeyTable {
    pub(crate) fn parse(text: &str) -> Self {
        let mut codes: Vec<(&str, u32)> = Vec::new();
        let mut keys = Vec::new();
        let mut single_group = true;
        for line in text.lines().map(str::trim) {
            if let Some((name, rest)) = line.strip_prefix('<').and_then(|l| l.split_once('>')) {
                let number = rest.trim().trim_start_matches('=').trim_end_matches(';');
                if let Ok(code) = number.trim().parse::<u32>() {
                    codes.push((name, code));
                }
            } else if let Some(rest) = line.strip_prefix("key <") {
                let Some((name, body)) = rest.split_once('>') else {
                    continue;
                };
                single_group &= !body.contains("Group2");
                let Some((_, list)) = body.rsplit_once('[') else {
                    continue;
                };
                let list = list.split(']').next().unwrap_or_default();
                let symbols = list.split(',').map(|s| s.trim().to_owned()).collect();
                if let Some((_, code)) = codes.iter().find(|(n, _)| *n == name.trim()) {
                    keys.push(MapKey {
                        code: *code,
                        symbols,
                    });
                }
            }
        }
        Self { keys, single_group }
    }

    pub(crate) fn single_group(&self) -> bool {
        self.single_group
    }
}

fn symbol_name_of(ch: char) -> Option<String> {
    if ch.is_ascii_alphanumeric() {
        return Some(ch.to_string());
    }
    PUNCTUATION
        .iter()
        .find(|(_, c)| *c == ch)
        .map(|(name, _)| (*name).to_owned())
}

fn matches_keysym(symbol: &str, name: &str, keysym: u32) -> bool {
    symbol == name
        || symbol
            .strip_prefix("0x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            == Some(keysym)
}

fn evdev_code(map_code: u32) -> u32 {
    map_code - KEYCODE_OFFSET
}

const NAMED_KEYS: [(u32, &str); 13] = [
    (0xff0d, "Return"),
    (0xff09, "Tab"),
    (0xff08, "BackSpace"),
    (0xff1b, "Escape"),
    (0xffff, "Delete"),
    (0xff52, "Up"),
    (0xff54, "Down"),
    (0xff51, "Left"),
    (0xff53, "Right"),
    (0xff50, "Home"),
    (0xff57, "End"),
    (0xff55, "Prior"),
    (0xff56, "Next"),
];
const MODIFIER_KEYSYMS: [(u32, ModifierMask); 8] = [
    (0xffe1, ModifierMask::SHIFT),
    (0xffe2, ModifierMask::SHIFT),
    (0xffe3, ModifierMask::CONTROL),
    (0xffe4, ModifierMask::CONTROL),
    (0xffe9, ModifierMask::ALT),
    (0xffea, ModifierMask::ALT),
    (0xffeb, ModifierMask::SUPER),
    (0xffec, ModifierMask::SUPER),
];

impl KeyTable {
    fn stroke_for_char(&self, ch: char) -> Option<Stroke> {
        let wanted = symbol_name_of(ch)?;
        self.keys.iter().find_map(|key| {
            let level = key
                .symbols
                .iter()
                .position(|s| matches_keysym(s, &wanted, u32::from(ch)))?;
            let modifiers = match level {
                0 => ModifierMask::NONE,
                1 => ModifierMask::SHIFT,
                _ => return None,
            };
            Some(Stroke {
                code: evdev_code(key.code),
                modifiers,
            })
        })
    }

    /// The key whose unshifted symbol is `wanted`.
    pub(crate) fn stroke_for_named(&self, wanted: &str, keysym: u32) -> Option<Stroke> {
        self.keys.iter().find_map(|map_key| {
            map_key
                .symbols
                .first()
                .is_some_and(|s| matches_keysym(s, wanted, keysym))
                .then_some(Stroke {
                    code: evdev_code(map_key.code),
                    modifiers: ModifierMask::NONE,
                })
        })
    }

    /// The evdev key and shift level that produce `keysym` on this map.
    pub(crate) fn stroke_for_keysym(&self, keysym: u32) -> Option<Stroke> {
        if let Some((_, name)) = NAMED_KEYS.iter().find(|(known, _)| *known == keysym) {
            return self.stroke_for_named(name, keysym);
        }
        char::from_u32(keysym)
            .filter(|ch| ch.is_ascii() && !ch.is_ascii_control())
            .and_then(|ch| self.stroke_for_char(ch))
    }
}

/// The modifier a keysym stands for: it changes the modifier state and sends
/// no key of its own.
pub(crate) fn modifier_of(keysym: u32) -> Option<ModifierMask> {
    MODIFIER_KEYSYMS
        .iter()
        .find_map(|(known, mask)| (*known == keysym).then_some(*mask))
}

/// The evdev key and shift level that produce `keysym` on the embedded map.
pub(crate) fn stroke_for_keysym(keysym: u32) -> Option<Stroke> {
    embedded().stroke_for_keysym(keysym)
}

#[cfg(test)]
#[path = "virtual_keymap_tests.rs"]
mod tests;

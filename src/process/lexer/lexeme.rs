// ──── 词元列表定义 ────

pub static BUILTINS: &[&str] = &[
    "var", "mut", "final",
    "fn", "return",
    "require", "ensure", "invariant",
    "struct", "use", "export",
    "type", "self", "Self",
    "trait", "impl",
    "module",
    "dyn", "static",
    "defer",
    "if", "else", "loop", "break", "continue",
    "spawn",
    "std", "builtin", "meta", "Meta",
    "no_run", "inline",
];

pub static BUILTIN_OBJECTS: &[&str] = &[
    "Ptr", "Ref", "Own", "Opt", "Union", "Enum", "Tuple", "Any",
    "type_of", "size_of", "length_of", "alignment_of",
    "as", "force_as",
];

pub static KEYWORDS: &[&str] = &[
    "_"
];

pub static SYMBOLS: &[&str] = &[
    "+", "-", "*", "/", "//", "%", "@", "**", "%%",
    "==", "!=", ">", "<", ">=", "<=", "?=",
    ":", ";", ",", ".", "..", "...", "::",
    "&&", "||", "!",
    "&", "|", "~", "^",
    "<<", ">>", "<<<", ">>>",
    "++", "--",
    "=", ":=", "::=", "..=",
    "<>", "->", "=>", "<-",
    "[", "]", "(", ")", "{", "}", "[[", "]]",
    "#[", "]#", "#{", "}#", "\\", "[:", ":]", "[[[", "]]]",
    "`", "?", "#", "$", "$$",
    "##", "#*", "*#"
];

pub static ATTRIBUTES: &[&str] = &[
    "no_return", "deprecated",
    "at_runtime", "deleted", "default",
    "impure",
];

pub static INSTRUCTION_MACROS: &[&str] = &[
    "include", "exclude", "macro", "define", "undef",
    "if", "else", "warning", "macro_rules",
];

// ──── TokenList: 懒初始化排序的查找表 ────
pub struct TokenList {
    data: &'static [&'static str],
    sorted: std::sync::OnceLock<Vec<&'static str>>,
}

impl TokenList {
    pub const fn new(data: &'static [&'static str]) -> Self {
        TokenList {
            data,
            sorted: std::sync::OnceLock::new(),
        }
    }

    fn sorted_vec(&self) -> &Vec<&'static str> {
        self.sorted.get_or_init(|| {
            let mut v: Vec<&'static str> = self.data.to_vec();
            v.sort();
            v
        })
    }

    pub fn is_contained(&self, sv: &str) -> bool {
        self.sorted_vec().binary_search(&sv).is_ok()
    }

    pub fn id(&self, sv: &str) -> Option<usize> {
        self.sorted_vec().binary_search(&sv).ok()
    }
}

// ──── 全局 TokenList 实例 ────
use std::sync::LazyLock;

pub static BUILTINS_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(BUILTINS));
pub static BUILTIN_OBJECTS_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(BUILTIN_OBJECTS));
pub static KEYWORDS_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(KEYWORDS));
pub static SYMBOLS_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(SYMBOLS));
pub static ATTRIBUTES_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(ATTRIBUTES));
pub static INSTRUCTION_MACROS_LIST: LazyLock<TokenList> = LazyLock::new(|| TokenList::new(INSTRUCTION_MACROS));

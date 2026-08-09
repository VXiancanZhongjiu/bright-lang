use std::sync::LazyLock;
use unicode_ident::{is_xid_start, is_xid_continue};

// ──── 编译期列表验证工具 ────

/// 编译期验证列表合法性：非空、无空字符串、无重复元素
const fn const_validate_list(data: &[&str]) -> bool {
    if data.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < data.len() {
        if data[i].is_empty() {
            return false;
        }
        let mut j = i + 1;
        while j < data.len() {
            if const_str_eq(data[i], data[j]) {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

const fn const_str_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let a = a.as_bytes();
    let b = b.as_bytes();
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// ──── 编译期标识符 / 符号字符合法性验证 ────

/// 标识符首字符：XID_Start | "$"
const fn is_ident_start_byte(c: u8) -> bool {
    (c >= b'a' && c <= b'z') || (c >= b'A' && c <= b'Z') || c == b'_' || c == b'$'
}

/// 标识符后续字符：XID_Continue | "$"
const fn is_ident_continue_byte(c: u8) -> bool {
    (c >= b'a' && c <= b'z') || (c >= b'A' && c <= b'Z')
        || (c >= b'0' && c <= b'9') || c == b'_' || c == b'$'
}

/// 验证字符串是否为合法标识符（仅检查 ASCII 范围，非 ASCII 字节宽松放过）
/// 非 ASCII 的完整 XID 属性由运行时 `validate_unicode_xid` 补充验证
const fn is_valid_identifier(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    // 首字符
    if !is_ident_start_byte(bytes[0]) && bytes[0] < 0x80 {
        return false;
    }
    // 后续字符
    let mut i = 1;
    while i < bytes.len() {
        if !is_ident_continue_byte(bytes[i]) && bytes[i] < 0x80 {
            return false;
        }
        i += 1;
    }
    true
}

/// 验证符号字符串：所有字符必须是 ASCII 可打印字符（0x21..=0x7E），
/// 且不能是字母、数字、下划线、$。
/// 即只允许纯标点运算符（如 + - * / < > 等）。
const fn is_valid_symbol(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        // 必须是 ASCII 可打印字符（不含空格）
        if c < 0x21 || c > 0x7E {
            return false;
        }
        // 排除字母、数字、下划线、$
        if (c >= b'a' && c <= b'z')
            || (c >= b'A' && c <= b'Z')
            || (c >= b'0' && c <= b'9')
            || c == b'_'
            || c == b'$'
        {
            return false;
        }
        i += 1;
    }
    true
}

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
            // 触发一次全局 Unicode XID 验证（const fn 无法覆盖的非 ASCII 部分）
            LazyLock::force(&_UNICODE_XID_CHECK);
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

// ──── 宏：一处定义列表 → 静态数组 + 编译期验证 + LazyLock TokenList ────

macro_rules! define_list {
    ($static_name:ident, $list_name:ident, [$($elem:expr),* $(,)?]) => {
        static $static_name: &[&str] = &[$($elem),*];
        const _: () = assert!(
            const_validate_list($static_name),
            concat!(stringify!($static_name), " 列表非法")
        );
        pub static $list_name: LazyLock<TokenList> = LazyLock::new(|| TokenList::new($static_name));
    };
}

// ──── 词元列表定义 ────

// KEYWORDS: 以 $ 开头的语言关键字
define_list!(KEYWORDS, KEYWORDS_LIST, [
    // 程序结构
    "$var", "$mut", "$const", "$final",
    "$fn", "$return", "$throw",
    "$require", "$ensure", "$invariant",
    "$struct", "$use", "$export",
    "$type", "$self", "$Self",
    "$enum", "$union",
    "$trait", "$impl",
    "$module",
    "$dyn", "$static",
    "$defer", "$pub",
    "$unsafe",
    // 控制流
    "$if", "$else", "$match",
    "$loop", "$break", "$continue",
    // 并发/系统
    "$spawn",
    "$std", "$builtin", "$meta", "$Meta",
    // 属性关键字
    "$no_run", "$inline",
    // 内置命名空间
    "$$",
]);

// BUILTINS: 编译器内置类型/函数（原 BuiltinObject）
define_list!(BUILTINS, BUILTINS_LIST, [
    "Ptr", "Ref", "Own", "Opt", "Union", "Enum", "Tuple", "Any",
    "type_of", "size_of", "length_of", "alignment_of",
    "as", "force_as",
]);

define_list!(SYMBOLS, SYMBOLS_LIST, [
    "+", "-", "*", "/", "//", "%", "@", "**", "%%",
    "==", "!=", ">", "<", ">=", "<=", "?=",
    ":", ";", ",", ".", "..", "...", "..<", "::",
    "&&", "||", "!",
    "&", "|", "~", "^",
    "<<", ">>",
    "++", "--",
    "=", ":=", "::=", "..=",
    "<>", "->", "=>", "<-",
    "[", "]", "(", ")", "{", "}", "[[", "]]",
    "#[", "]#", "#{", "}#", "\\", "[:", ":]", "[[[", "]]]",
    "`", "?", "#",
    "##", "#*", "*#",
    // 注: $ 和 $$ 已从符号列表中移除 — 它们现在是标识符字符 / Keyword
]);

define_list!(ATTRIBUTES, ATTRIBUTES_LIST, [
    "no_return", "deprecated",
    "at_runtime", "deleted", "default",
    "impure",
]);

define_list!(INSTRUCTION_MACROS, INSTRUCTION_MACROS_LIST, [
    "include", "exclude", "macro", "define", "undef",
    "if", "else", "warning", "macro_rules",
]);

// ──── 编译期字符合法性断言 ────

/// 遍历列表中的所有元素，确保每个都是合法标识符
const fn assert_all_valid_identifiers(list: &[&str]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if !is_valid_identifier(list[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// 遍历列表中的所有元素，确保每个都是合法符号（不含字母数字下划线）
const fn assert_all_valid_symbols(list: &[&str]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if !is_valid_symbol(list[i]) {
            return false;
        }
        i += 1;
    }
    true
}

const _: () = assert!(assert_all_valid_identifiers(KEYWORDS), "KEYWORDS 包含非法标识符");
const _: () = assert!(assert_all_valid_identifiers(BUILTINS), "BUILTINS 包含非法标识符");
const _: () = assert!(assert_all_valid_identifiers(ATTRIBUTES), "ATTRIBUTES 包含非法标识符");
const _: () = assert!(assert_all_valid_identifiers(INSTRUCTION_MACROS), "INSTRUCTION_MACROS 包含非法标识符");
const _: () = assert!(assert_all_valid_symbols(SYMBOLS), "SYMBOLS 包含字母、数字、下划线、$ 或非 ASCII 可打印字符");

// ──── 运行时 Unicode XID 验证（const fn 无法覆盖的非 ASCII 部分）────
// 使用 unicode-ident crate 提供标准的 is_xid_start / is_xid_continue

/// 运行时验证列表中每个元素是否满足完整 Unicode 标识符规则：
/// `<Identifier> = (<XID_Start> | "$"), (<XID_Continue> | "$")*`
fn validate_unicode_xid(list: &[&str], name: &str) {
    for &s in list {
        let mut chars = s.chars();
        // 首字符：XID_Start | "$"
        match chars.next() {
            Some(c) if c == '$' || is_xid_start(c) => {}
            Some(c) => panic!("{name} 中 '{s}' 的首字符 '{c}' 不是合法 XID_Start"),
            None => panic!("{name} 包含空字符串"),
        }
        // 后续字符：XID_Continue | "$"
        for c in chars {
            if c != '$' && !is_xid_continue(c) {
                panic!("{name} 中 '{s}' 的字符 '{c}' 不是合法 XID_Continue");
            }
        }
    }
}

/// 首次访问任意 TokenList 时触发一次完整的 Unicode XID 验证
static _UNICODE_XID_CHECK: LazyLock<()> = LazyLock::new(|| {
    validate_unicode_xid(KEYWORDS, "KEYWORDS");
    validate_unicode_xid(BUILTINS, "BUILTINS");
    validate_unicode_xid(ATTRIBUTES, "ATTRIBUTES");
    validate_unicode_xid(INSTRUCTION_MACROS, "INSTRUCTION_MACROS");
});

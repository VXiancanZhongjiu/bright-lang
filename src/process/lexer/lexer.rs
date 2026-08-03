// ──── lexer 子模块声明 ────
use super::basic_lexer::BasicLexer;
use super::rewriter::TokenRewriter;
use super::token::{Token, TokenType};
use std::collections::HashSet;
use std::fmt;

// ──── ErrorStorage: 非模板错误存储结构 ────
pub struct ErrorStorage {
    message: String,
    token: Token,
}

impl ErrorStorage {
    pub fn new(token: Token, message: String) -> Self {
        ErrorStorage { message, token }
    }

    pub fn token(&self) -> &Token {
        &self.token
    }
}

impl fmt::Display for ErrorStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}，在行 {}，列 {}",
            self.message, self.token.line, self.token.column
        )
    }
}

// ──── 整数位宽信息 ────
struct IntWidthInfo {
    suffix: &'static str,
    bits: usize,
    is_signed: bool,
}

static INT_WIDTH_TABLE: [IntWidthInfo; 10] = [
    IntWidthInfo {
        suffix: "i8",
        bits: 8,
        is_signed: true,
    },
    IntWidthInfo {
        suffix: "u8",
        bits: 8,
        is_signed: false,
    },
    IntWidthInfo {
        suffix: "i16",
        bits: 16,
        is_signed: true,
    },
    IntWidthInfo {
        suffix: "u16",
        bits: 16,
        is_signed: false,
    },
    IntWidthInfo {
        suffix: "i32",
        bits: 32,
        is_signed: true,
    },
    IntWidthInfo {
        suffix: "u32",
        bits: 32,
        is_signed: false,
    },
    IntWidthInfo {
        suffix: "i64",
        bits: 64,
        is_signed: true,
    },
    IntWidthInfo {
        suffix: "u64",
        bits: 64,
        is_signed: false,
    },
    IntWidthInfo {
        suffix: "i128",
        bits: 128,
        is_signed: true,
    },
    IntWidthInfo {
        suffix: "u128",
        bits: 128,
        is_signed: false,
    },
];

// ──── 十进制整数最大值查找表 ────
struct DecimalMaxInfo {
    bits: usize,
    signed_max: &'static str,
    unsigned_max: &'static str,
}

static DECIMAL_MAX_TABLE: [DecimalMaxInfo; 5] = [
    DecimalMaxInfo {
        bits: 8,
        signed_max: "127",
        unsigned_max: "255",
    },
    DecimalMaxInfo {
        bits: 16,
        signed_max: "32767",
        unsigned_max: "65535",
    },
    DecimalMaxInfo {
        bits: 32,
        signed_max: "2147483647",
        unsigned_max: "4294967295",
    },
    DecimalMaxInfo {
        bits: 64,
        signed_max: "9223372036854775807",
        unsigned_max: "18446744073709551615",
    },
    DecimalMaxInfo {
        bits: 128,
        signed_max: "170141183460469231731687303715884105727",
        unsigned_max: "340282366920938463463374607431768211455",
    },
];

// ──── Lexer ────
pub struct Lexer {
    builder: BasicLexer,
    bracket_matching_stack: Vec<Token>,
    errors: Vec<ErrorStorage>,
    tokens: Vec<Token>,
}

impl Lexer {
    pub fn new() -> Self {
        Lexer {
            builder: BasicLexer::new(),
            bracket_matching_stack: Vec::new(),
            errors: Vec::new(),
            tokens: Vec::new(),
        }
    }

    pub fn from_file(path: &str) -> Self {
        Lexer::from_builder(BasicLexer::from_file(path))
    }

    pub fn from_source(source: &str) -> Self {
        Lexer::from_builder(BasicLexer::from_source(source.to_string()))
    }

    fn from_builder(builder: BasicLexer) -> Self {
        let mut lexer = Lexer {
            builder,
            bracket_matching_stack: Vec::new(),
            errors: Vec::new(),
            tokens: Vec::new(),
        };
        lexer.initialize();
        lexer
    }

    fn initialize(&mut self) {
        // 第一次词法分析（不含 #include 语义）
        let first_pass = self.builder.all_tokens();

        // 预处理：处理 #include / #exclude 指令，产出位置感知的动作列表
        let mut pp = TokenRewriter::new(&mut self.errors);
        let actions = pp.process(&first_pass);

        // 注入预处理动作，第二次词法分析（all_tokens 内部会 reset）
        self.builder.apply_preprocessor_actions(actions);
        self.tokens = self.builder.all_tokens();
    }

    pub fn check_all_errors(&mut self) {
        let mut error_positions: HashSet<usize> = HashSet::new(); // 已报错 token 的位置，防止重复报错
        let tokens = self.tokens.clone(); // 克隆以避免借用冲突

        for token in &tokens {
            // 括号匹配和未知词元检查始终执行（结构性检查）
            self.check_all_brackets_matching(token);
            // 若该 token 已报过错，跳过后续值相关检查
            if error_positions.contains(&token.position) {
                continue;
            }

            // 每次 check 前后对比错误数，若新增错误则记录并跳过后续检查
            macro_rules! run_check_and_dedup {
                ($self:expr, $token:expr, $fn:ident, $error_positions:expr) => {
                    let err_before = $self.errors.len();
                    $self.$fn($token);
                    if $self.errors.len() > err_before {
                        $error_positions.insert($token.position);
                        continue;
                    }
                };
            }

            run_check_and_dedup!(self, token, check_number_literal_overflow, error_positions);
            run_check_and_dedup!(self, token, check_number_literal_prefix, error_positions);
            run_check_and_dedup!(self, token, check_number_literal_suffix, error_positions);
            run_check_and_dedup!(self, token, check_number_literal_split, error_positions);
            run_check_and_dedup!(self, token, check_unclosed_split, error_positions);
            run_check_and_dedup!(self, token, check_escape_sequence, error_positions);
            run_check_and_dedup!(self, token, check_attribute, error_positions);
            run_check_and_dedup!(self, token, check_macro_instruction, error_positions);
            run_check_and_dedup!(self, token, check_builtin, error_positions);
            run_check_and_dedup!(self, token, check_builtin_object, error_positions);
        }

        // 检查栈中是否还有未匹配的左括号
        while let Some(unmatched_token) = self.bracket_matching_stack.pop() {
            self.errors.push(ErrorStorage::new(
                unmatched_token.clone(),
                format!("未匹配的括号: '{}'", unmatched_token.lexeme),
            ));
        }
    }

    pub fn all_tokens(&self) -> &Vec<Token> {
        &self.tokens
    }

    pub fn errors(&self) -> &Vec<ErrorStorage> {
        &self.errors
    }

    pub fn basic_lexer(&self) -> &BasicLexer {
        &self.builder
    }

    pub fn is_source_valid(&self) -> bool {
        self.builder.is_source_valid()
    }

    // ──── 私有检查函数 ────

    fn check_all_brackets_matching(&mut self, token: &Token) {
        if token.token_type == TokenType::Unknown {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("未知词元: '{}'", token.lexeme),
            ));
        }

        let check_bracket_helper = |lexer: &mut Lexer, token: &Token, open: &str, close: &str| {
            if token.is_match(open, TokenType::Symbol) {
                lexer.bracket_matching_stack.push(token.clone());
            }
            if token.is_match(close, TokenType::Symbol) {
                if !lexer.bracket_matching_stack.is_empty()
                    && lexer
                        .bracket_matching_stack
                        .last()
                        .unwrap()
                        .is_match(open, TokenType::Symbol)
                {
                    lexer.bracket_matching_stack.pop();
                } else {
                    lexer.errors.push(ErrorStorage::new(
                        token.clone(),
                        format!("未匹配的括号: '{}'", token.lexeme),
                    ));
                }
            }
        };

        check_bracket_helper(self, token, "{", "}");
        check_bracket_helper(self, token, "[", "]");
        check_bracket_helper(self, token, "(", ")");
        check_bracket_helper(self, token, "[[", "]]");
        check_bracket_helper(self, token, "[:", ":]");
        check_bracket_helper(self, token, "#[", "]#");
        check_bracket_helper(self, token, "#{", "}#");
        check_bracket_helper(self, token, "[[[", "]]]");
    }

    fn check_number_literal_overflow(&mut self, token: &Token) {
        if token.token_type != TokenType::Integral {
            return;
        }

        let lexeme = &token.lexeme;
        let (num_str, suffix) = if let Some(pos) = lexeme.find('_') {
            (&lexeme[..pos], Some(&lexeme[pos + 1..]))
        } else {
            (lexeme.as_str(), None)
        };

        // 检查后缀是否有效
        if let Some(suffix) = suffix {
            let valid_suffixes = [
                "i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "i128", "u128",
            ];
            if !valid_suffixes.contains(&suffix) {
                return; // 后缀无效，由 check_number_literal_suffix 处理
            }
        }

        // 移除数字分隔符
        let clean_num: String = num_str.chars().filter(|&c| c != '\'').collect();

        // 确定进制并提取纯数字位
        let (base, digits) = if clean_num.len() >= 2 && clean_num.starts_with('0') {
            match clean_num.chars().nth(1) {
                Some('x') | Some('X') => (16, clean_num[2..].to_uppercase()),
                Some('o') | Some('O') => (8, clean_num[2..].to_string()),
                Some('b') | Some('B') => (2, clean_num[2..].to_string()),
                _ => (10, clean_num),
            }
        } else {
            (10, clean_num)
        };

        // 去掉前导零
        let digits = if let Some(pos) = digits.find(|c: char| c != '0') {
            digits[pos..].to_string()
        } else {
            "0".to_string()
        };

        // 从查找表确定类型位宽和符号性
        let mut bits = 32;
        let mut is_signed = true;
        if let Some(suffix) = suffix {
            for info in &INT_WIDTH_TABLE {
                if info.suffix == suffix {
                    bits = info.bits;
                    is_signed = info.is_signed;
                    break;
                }
            }
        }
        let value_bits = if is_signed { bits - 1 } else { bits };

        // 生成同进制的最大值字符串
        let max_str = if base == 10 {
            // 十进制：从查找表获取预计算最大值
            let mut result = String::new();
            for info in &DECIMAL_MAX_TABLE {
                if info.bits == bits {
                    result = if is_signed {
                        info.signed_max.to_string()
                    } else {
                        info.unsigned_max.to_string()
                    };
                    break;
                }
            }
            result
        } else {
            // 十六/八/二进制：按位宽逐位生成最大值字符串
            let hex_digits = "0123456789ABCDEF";
            let bits_per_digit: i32 = match base {
                2 => 1,
                8 => 3,
                _ => 4,
            };
            let mut remaining = value_bits as i32;
            let mut result = String::new();
            while remaining > 0 {
                let chunk = if remaining < bits_per_digit {
                    remaining
                } else {
                    bits_per_digit
                };
                let digit_val = (1 << chunk) - 1;
                if base == 16 {
                    result = format!(
                        "{}{}",
                        hex_digits.chars().nth(digit_val as usize).unwrap(),
                        result
                    );
                } else {
                    result = format!("{}{}", (b'0' + digit_val as u8) as char, result);
                }
                remaining -= chunk;
            }
            result
        };

        // 同进制字符串比较：先比长度，再逐位比较
        if digits.len() > max_str.len() || (digits.len() == max_str.len() && digits > max_str) {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!(
                    "整数溢出: '{}' 超过 {} 位{}整数的最大值",
                    lexeme,
                    bits,
                    if is_signed { "有符号" } else { "无符号" }
                ),
            ));
        }
    }

    fn check_number_literal_prefix(&mut self, token: &Token) {
        if token.token_type != TokenType::Integral {
            return;
        }

        let lexeme = &token.lexeme;
        // 提取数字部分（去掉 _后缀）
        let num_part = if let Some(pos) = lexeme.find('_') {
            &lexeme[..pos]
        } else {
            lexeme.as_str()
        };

        // 去除分隔符
        let clean: String = num_part.chars().filter(|&c| c != '\'').collect();

        if clean.len() >= 2 && clean.starts_with('0') {
            let prefix_name = match clean.chars().nth(1) {
                Some('x') | Some('X') => "十六进制",
                Some('o') | Some('O') => "八进制",
                Some('b') | Some('B') => "二进制",
                _ => return, // 不是已知前缀，无需检查
            };
            if clean.len() == 2 {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("{}前缀后缺少有效数字: '{}'", prefix_name, lexeme),
                ));
            }
        }
    }

    fn check_escape_sequence(&mut self, token: &Token) {
        if token.token_type != TokenType::String && token.token_type != TokenType::Char {
            return;
        }

        let lexeme = &token.lexeme;

        // 确定内容起止位置：跳过开头和结尾的引号
        let (start, end) = if token.token_type == TokenType::String
            && lexeme.len() >= 2
            && lexeme.starts_with('"')
        {
            (
                1,
                if lexeme.ends_with('"') {
                    lexeme.len() - 1
                } else {
                    lexeme.len()
                },
            )
        } else if token.token_type == TokenType::Char
            && lexeme.len() >= 2
            && lexeme.starts_with('\'')
        {
            (
                1,
                if lexeme.ends_with('\'') {
                    lexeme.len() - 1
                } else {
                    lexeme.len()
                },
            )
        } else {
            return;
        };

        let chars: Vec<char> = lexeme.chars().collect();
        let mut i = start;
        while i < end {
            if chars[i] != '\\' {
                i += 1;
                continue;
            }
            i += 1; // 指向转义字符
            if i >= end {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("转义序列不完整: '{}'", lexeme),
                ));
                return;
            }
            match chars[i] {
                '\\' | '\'' | '"' | 'n' | 'r' | 't' | '0' => {
                    i += 1;
                }
                'x' => {
                    // \xNN：恰好两个十六进制数字
                    if i + 2 >= end
                        || !chars[i + 1].is_ascii_hexdigit()
                        || !chars[i + 2].is_ascii_hexdigit()
                    {
                        self.errors.push(ErrorStorage::new(
                            token.clone(),
                            format!("无效的十六进制转义序列: '{}'", lexeme),
                        ));
                        return;
                    }
                    i += 3;
                }
                'u' => {
                    // \uNNNN：恰好四个十六进制数字
                    if i + 4 >= end {
                        self.errors.push(ErrorStorage::new(
                            token.clone(),
                            format!("无效的 Unicode 转义序列: '{}'", lexeme),
                        ));
                        return;
                    }
                    for j in 1..=4 {
                        if !chars[i + j].is_ascii_hexdigit() {
                            self.errors.push(ErrorStorage::new(
                                token.clone(),
                                format!("无效的 Unicode 转义序列: '{}'", lexeme),
                            ));
                            return;
                        }
                    }
                    i += 5;
                }
                'U' => {
                    // \UNNNNNNNN：恰好八个十六进制数字
                    if i + 8 >= end {
                        self.errors.push(ErrorStorage::new(
                            token.clone(),
                            format!("无效的 Unicode 转义序列: '{}'", lexeme),
                        ));
                        return;
                    }
                    for j in 1..=8 {
                        if !chars[i + j].is_ascii_hexdigit() {
                            self.errors.push(ErrorStorage::new(
                                token.clone(),
                                format!("无效的 Unicode 转义序列: '{}'", lexeme),
                            ));
                            return;
                        }
                    }
                    i += 9;
                }
                _ => {
                    self.errors.push(ErrorStorage::new(
                        token.clone(),
                        format!("无效的转义字符: '\\{}'", chars[i]),
                    ));
                    return;
                }
            }
        }
    }

    fn check_number_literal_suffix(&mut self, token: &Token) {
        if token.token_type != TokenType::Integral && token.token_type != TokenType::Decimal {
            return;
        }

        let lexeme = &token.lexeme;
        let underscore_pos = lexeme.find('_');
        if underscore_pos.is_none() {
            return;
        }

        let suffix = &lexeme[underscore_pos.unwrap() + 1..];
        if suffix.is_empty() {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("无效的数字后缀: '{}'", lexeme),
            ));
            return;
        }

        // 检查整数后缀
        if token.token_type == TokenType::Integral {
            let valid_suffixes = [
                "i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "i128", "u128",
            ];
            if !valid_suffixes.contains(&suffix) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("无效的整数后缀: '{}'", lexeme),
                ));
            }
        }
        // 检查小数后缀
        else if token.token_type == TokenType::Decimal {
            let valid_suffixes = ["f32", "f64"];
            if !valid_suffixes.contains(&suffix) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("无效的小数后缀: '{}'", lexeme),
                ));
            }
        }
    }

    fn check_number_literal_split(&mut self, token: &Token) {
        if token.token_type != TokenType::Integral && token.token_type != TokenType::Decimal {
            return;
        }

        let lexeme = &token.lexeme;
        // 提取数字部分（去掉 _后缀）
        let suffix_pos = lexeme.find('_');
        let num_part = if let Some(pos) = suffix_pos {
            &lexeme[..pos]
        } else {
            lexeme.as_str()
        };

        // 空数字部分不合法
        if num_part.is_empty() {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("数字字面量缺少有效数字部分: '{}'", lexeme),
            ));
            return;
        }

        // 检查数字分隔符位置
        for (i, c) in num_part.char_indices() {
            if c != '\'' {
                continue;
            }

            // 分隔符不能出现在数字部分的开头
            if i == 0 {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("数字分隔符位置无效: '{}'", lexeme),
                ));
                return;
            }
            // 分隔符不能出现在数字部分的结尾
            if i == num_part.len() - 1 {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("数字分隔符位置无效: '{}'", lexeme),
                ));
                return;
            }
            // 分隔符不能连续出现
            let chars: Vec<char> = num_part.chars().collect();
            if i + 1 < num_part.len() && chars[i + 1] == '\'' {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("连续的数字分隔符: '{}'", lexeme),
                ));
                return;
            }
        }
    }

    fn check_unclosed_split(&mut self, token: &Token) {
        if token.token_type == TokenType::String && !token.lexeme.ends_with('"') {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("未关闭的字符串: '{}'", token.lexeme),
            ));
        }
        if token.token_type == TokenType::RawString {
            let lexeme = &token.lexeme;
            if lexeme.len() < 4 || !lexeme.starts_with("R\"") {
                return;
            }
            let paren_pos = lexeme[2..].find('(');
            if paren_pos.is_none() {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("未关闭的原始字符串: '{}'", lexeme),
                ));
                return;
            }
            let paren_pos = paren_pos.unwrap() + 2;
            let delimiter = &lexeme[2..paren_pos];
            let expected_end = format!("){}", delimiter) + "\"";
            if lexeme.len() < expected_end.len() || !lexeme.ends_with(&expected_end) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("未关闭的原始字符串: '{}'", lexeme),
                ));
            }
        }
        if token.token_type == TokenType::Char
            && (token.lexeme.len() < 2 || !token.lexeme.ends_with('\''))
        {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("未关闭的字符: '{}'", token.lexeme),
            ));
        }
    }

    fn check_builtin(&mut self, token: &Token) {
        if token.token_type == TokenType::Builtin {
            if !super::lexeme::BUILTINS_LIST.is_contained(&token.lexeme) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("未知的内置指令: '{}'", token.lexeme),
                ));
            }
        }
    }

    fn check_builtin_object(&mut self, token: &Token) {
        if token.token_type == TokenType::BuiltinObject
            && !super::lexeme::BUILTIN_OBJECTS_LIST.is_contained(&token.lexeme)
        {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("未知的内置对象: '{}'", token.lexeme),
            ));
        }
    }

    fn check_attribute(&mut self, token: &Token) {
        if token.token_type == TokenType::Attribute
            && !super::lexeme::ATTRIBUTES_LIST.is_contained(&token.lexeme)
        {
            self.errors.push(ErrorStorage::new(
                token.clone(),
                format!("未知的属性: '{}'", token.lexeme),
            ));
        }
    }

    fn check_macro_instruction(&mut self, token: &Token) {
        if token.token_type == TokenType::MacroInstruction {
            let lexeme = &token.lexeme;
            let name = if lexeme.len() > 1 && lexeme.starts_with('#') {
                &lexeme[1..]
            } else {
                lexeme.as_str()
            };
            if !super::lexeme::INSTRUCTION_MACROS_LIST.is_contained(name) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("未知的宏指令: '{}'", lexeme),
                ));
            }
        }
    }
}

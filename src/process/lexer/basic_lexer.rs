use super::lexeme;
use super::token::{Token, TokenType};
use std::collections::HashSet;

// ──── 预处理动作：记录在某位置需要改变 _use_set / _use_all ────
#[derive(Debug, Clone)]
pub enum UseActionType {
    AddToSet,
    RemoveFromSet,
    SetUseAll,
    ClearUseAll,
}

#[derive(Debug, Clone)]
pub struct UseAction {
    pub position: usize, // 源码字节偏移，从此位置起生效
    pub action_type: UseActionType,
    pub name: String, // 仅 AddToSet / RemoveFromSet 使用
}

// ──── 基础词法分析器 ────
pub struct BasicLexer {
    source: String,              // 源代码
    source_valid: bool,          // 源代码是否有效加载
    pos: usize,                  // 当前位置
    line: usize,                 // 当前行号
    column: usize,               // 当前列号
    start_pos: usize,            // 当前token起始位置
    start_line: usize,           // 当前token起始行号
    start_column: usize,         // 当前token起始列号
    in_attribute_list: bool,     // 是否在属性列表中（@[...]）
    in_block_comment: bool,      // 是否在 [[[...]]] 注释中
    in_line_comment: bool,       // 是否在 ## 单行注释中
    prev_token: Token,           // 上一token（非换行）
    last_token: Token,           // 上一token（非换行）    // 预处理位置感知状态
    use_actions: Vec<UseAction>, // 预处理注入的动作列表（按 position 排序）
    use_action_idx: usize,       // 当前已处理的 action 下标
    use_set: HashSet<String>,    // 当前有效的 #include $var 集合
    use_all: bool,               // 当前有效的 #include all_builtins 标志
}

impl BasicLexer {
    pub fn new() -> Self {
        BasicLexer {
            source: String::new(),
            source_valid: true,
            pos: 0,
            line: 1,
            column: 1,
            start_pos: 0,
            start_line: 1,
            start_column: 1,
            in_attribute_list: false,
            in_block_comment: false,
            in_line_comment: false,
            prev_token: Token::default_token(),
            last_token: Token::default_token(),
            use_actions: Vec::new(),
            use_action_idx: 0,
            use_set: HashSet::new(),
            use_all: false,
        }
    }

    pub fn from_source(source: String) -> Self {
        BasicLexer {
            source,
            ..BasicLexer::new()
        }
    }

    pub fn from_file(filename: &str) -> Self {
        match std::fs::read_to_string(filename) {
            Ok(content) => BasicLexer::from_source(content),
            Err(e) => {
                eprintln!("无法打开文件: {} ({})", filename, e);
                let mut lexer = BasicLexer::new();
                lexer.source_valid = false;
                lexer
            }
        }
    }

    pub fn is_at_end(&self) -> bool {
        self.pos >= self.source.len()
    }

    pub fn is_source_valid(&self) -> bool {
        self.source_valid
    }

    pub fn reset(&mut self) {
        self.pos = 0;
        self.line = 1;
        self.column = 1;
        self.prev_token = Token::default_token();
        self.last_token = Token::default_token();
        self.in_attribute_list = false;
        self.in_block_comment = false;
        self.in_line_comment = false;
        self.use_action_idx = 0;
        self.use_set.clear();
        self.use_all = false;
    }

    pub fn apply_preprocessor_actions(&mut self, actions: Vec<UseAction>) {
        self.use_actions = actions;
    }

    // ──── 构造 Token ────
    fn make_token(&self, token_type: TokenType) -> Token {
        let lexeme = self.source[self.start_pos..self.pos].to_string();
        Token::new(
            token_type,
            lexeme,
            self.start_line,
            self.start_column,
            self.start_pos,
        )
    }

    // ──── UTF-8 码点处理 ────
    // 解码 pos 字节偏移处的 UTF-8 序列，返回 (码点, 字节长度)
    fn decode_utf8_at(&self, pos: usize) -> (char, usize) {
        if pos >= self.source.len() {
            return ('\0', 0);
        }
        let bytes = self.source.as_bytes();
        let b = bytes[pos];
        let (cp, len) = if b < 0x80 {
            (b as u32, 1)
        } else if b < 0xE0 {
            ((b & 0x1F) as u32, 2)
        } else if b < 0xF0 {
            ((b & 0x0F) as u32, 3)
        } else {
            ((b & 0x07) as u32, 4)
        };

        if pos + len > self.source.len() {
            return ('\0', 0);
        }

        let mut cp = cp;
        for j in 1..len {
            let cb = bytes[pos + j];
            if (cb & 0xC0) != 0x80 {
                return ('\0', 0); // 非法续字节
            }
            cp = (cp << 6) | ((cb & 0x3F) as u32);
        }
        // Safety: 从 UTF-8 内容解码的码点总是有效的
        unsafe { (char::from_u32_unchecked(cp), len) }
    }

    // 向后遍历 offset 个码点，返回码点值（offset=0 即当前位置）
    fn peek(&self, offset: usize) -> char {
        // ASCII 快速路径：绝大多数源码字符为 ASCII
        if self.pos + offset < self.source.len() {
            let b = self.source.as_bytes()[self.pos + offset];
            if b < 0x80 {
                return b as char;
            }
        }
        // 非 ASCII 或越界：完整 UTF-8 解码
        let mut pos = self.pos;
        for i in 0..=offset {
            let (cp, len) = self.decode_utf8_at(pos);
            if len == 0 {
                return '\0';
            }
            if i == offset {
                return cp;
            }
            pos += len;
        }
        '\0'
    }

    // 前进一个码点，返回码点值
    fn advance(&mut self) -> char {
        let (cp, len) = self.decode_utf8_at(self.pos);
        if len == 0 {
            return '\0';
        }
        self.pos += len;
        if cp == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        cp
    }

    fn skip_whitespace(&mut self) {
        loop {
            let c = self.peek(0);
            if c == ' ' || c == '\t' || c == '\r' {
                self.advance();
            } else {
                break;
            }
        }
    }

    fn scan_identifier(&mut self) -> Token {
        loop {
            let c = self.peek(0);
            // ASCII 字母数字/下划线/$，或非 ASCII 码点 → 视为标识符字符
            if (c >= 'a' && c <= 'z')
                || (c >= 'A' && c <= 'Z')
                || (c >= '0' && c <= '9')
                || c == '_'
                || c == '$'
                || (c as u32) > 127
            {
                self.advance();
            } else {
                break;
            }
        }

        let lexeme = self.source[self.start_pos..self.pos].to_string();
        self.classify_identifier_token(&lexeme)
    }

    // ──── 标识符分类：通过查表确定 Token 类型 ────
    /// $ 已内嵌在标识符词素中（如 "$var"、"$$"），不再需要前缀分割逻辑。
    /// 优先级：Keyword > Builtin > use_set > use_all > Attribute > Identifier
    fn classify_identifier_token(&mut self, lexeme: &str) -> Token {
        // 以 $ 开头 → 查 KEYWORDS 列表（如 $var, $fn, $$）
        if lexeme.starts_with('$') {
            if lexeme::KEYWORDS_LIST.is_contained(lexeme) {
                return self.make_token(TokenType::Keyword);
            }
            // $ 开头但不是关键字 → 普通标识符
            return self.make_token(TokenType::Identifier);
        }

        // #identifier → MacroInstruction（由上次扫描到 # Symbol 时触发）
        if self.last_token.is_match("#", TokenType::Symbol) {
            return self.make_token(TokenType::MacroInstruction);
        }

        // 检查非 $ 开头关键字（如 _）
        if lexeme::KEYWORDS_LIST.is_contained(lexeme) {
            return self.make_token(TokenType::Keyword);
        }

        // 检查编译器内置类型/函数（原 BuiltinObject：Ptr, Ref, as, type_of 等）
        if lexeme::BUILTINS_LIST.is_contained(lexeme) {
            return self.make_token(TokenType::Builtin);
        }

        // ── 以下为 #include / #exclude 相关逻辑（暂时保留死代码）──
        self.apply_pending_use_actions();

        // 检查是否在 #include 白名单中（仅 _use_all == false 时生效）
        if !self.use_all && self.use_set.contains(lexeme) {
            return self.make_token(TokenType::Builtin);
        }

        // #include all_builtins 模式下，所有内置标识符自动识别为 Builtin（排除黑名单中的项）
        if self.use_all
            && lexeme::BUILTINS_LIST.is_contained(lexeme)
            && !self.use_set.contains(lexeme)
        {
            return self.make_token(TokenType::Builtin);
        }

        // 检查是否在属性列表中
        if self.in_attribute_list {
            return self.make_token(TokenType::Attribute);
        }

        self.make_token(TokenType::Identifier)
    }

    // ──── 应用当前位置已触发的 #include / #exclude 动作 ────
    fn apply_pending_use_actions(&mut self) {
        while self.use_action_idx < self.use_actions.len()
            && self.use_actions[self.use_action_idx].position <= self.start_pos
        {
            let action = &self.use_actions[self.use_action_idx];
            match action.action_type {
                UseActionType::AddToSet => {
                    if self.use_all {
                        self.use_set.remove(&action.name); // 从黑名单中移除，重新包含
                    } else {
                        self.use_set.insert(action.name.clone()); // 添加到白名单
                    }
                }
                UseActionType::RemoveFromSet => {
                    if self.use_all {
                        self.use_set.insert(action.name.clone()); // 添加到黑名单，排除该项
                    } else {
                        self.use_set.remove(&action.name); // 从白名单中移除
                    }
                }
                UseActionType::SetUseAll => {
                    self.use_all = true;
                    self.use_set.clear(); // 清空黑名单，所有 builtin 生效
                }
                UseActionType::ClearUseAll => {
                    self.use_all = false;
                    self.use_set.clear(); // 清空白名单，所有 builtin 失效
                }
            }
            self.use_action_idx += 1;
        }
    }

    fn scan_string(&mut self) -> Token {
        self.advance(); // 跳过开头的 "

        while !self.is_at_end() {
            let c = self.peek(0);

            if c == '\n' {
                break;
            }

            self.advance();

            // 处理转义序列：跳过 \ 及其后一个字符，保证 \" 不会错误闭合字符串
            if c == '\\' {
                if !self.is_at_end() {
                    self.advance(); // 跳过被转义的字符
                }
                continue;
            }

            if c == '"' {
                return self.make_token(TokenType::String);
            }
        }

        self.make_token(TokenType::String)
    }

    fn scan_char(&mut self) -> Token {
        self.advance(); // 跳过开头的 '

        while !self.is_at_end() {
            let c = self.peek(0);

            if c == '\n' {
                break;
            }

            self.advance();

            // 处理转义序列：跳过 \ 及其后一个字符，保证 \' 不会错误闭合字符
            if c == '\\' {
                if !self.is_at_end() {
                    self.advance(); // 跳过被转义的字符
                }
                continue;
            }

            if c == '\'' {
                return self.make_token(TokenType::Char);
            }
        }

        self.make_token(TokenType::Char)
    }

    fn scan_raw_string(&mut self) -> Token {
        self.advance(); // 跳过R
        self.advance(); // 跳过第一个"

        // 扫描分隔符（保留码点，避免 char 截断多字节字符）
        let mut delimiter: Vec<char> = Vec::new();
        while !self.is_at_end() && self.peek(0) != '(' {
            delimiter.push(self.peek(0));
            self.advance();
        }

        if self.peek(0) != '(' {
            return self.make_token(TokenType::RawString);
        }

        self.advance(); // 跳过(

        // 扫描内容直到找到 )delimiter"
        while !self.is_at_end() {
            if self.peek(0) == ')' {
                // 检查是否是结束标记
                let mut matched = true;
                for (i, &del_c) in delimiter.iter().enumerate() {
                    if self.peek(1 + i) != del_c {
                        matched = false;
                        break;
                    }
                }

                if matched && self.peek(1 + delimiter.len()) == '"' {
                    // 找到结束标记
                    self.advance(); // 跳过)
                    for _ in 0..delimiter.len() {
                        self.advance(); // 跳过分隔符
                    }
                    self.advance(); // 跳过"
                    return self.make_token(TokenType::RawString);
                }
            }

            self.advance();
        }

        self.make_token(TokenType::RawString)
    }

    fn scan_number(&mut self) -> Token {
        let mut has_dot = false;

        // 扫描整数部分
        while self.peek(0) >= '0' && self.peek(0) <= '9' {
            self.advance();

            // 检查数字分隔符
            if self.peek(0) == '\'' && self.peek(1) >= '0' && self.peek(1) <= '9' {
                self.advance(); // 跳过单引号
            }
        }

        // 检测 0x/0o/0b 前缀（仅当只消耗了一个 '0' 时有效）
        let mut has_prefix = false;
        if self.pos - self.start_pos == 1 && self.source.as_bytes()[self.start_pos] == b'0' {
            let prefix_c = self.peek(0);
            if prefix_c == 'x' || prefix_c == 'X' {
                has_prefix = true;
                self.advance(); // 跳过 x/X
                                // 扫描十六进制数字 0-9 a-f A-F
                loop {
                    let c = self.peek(0);
                    if (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F') {
                        self.advance();
                        // 检查数字分隔符
                        if self.peek(0) == '\'' {
                            let nc = self.peek(1);
                            if (nc >= '0' && nc <= '9')
                                || (nc >= 'a' && nc <= 'f')
                                || (nc >= 'A' && nc <= 'F')
                            {
                                self.advance(); // 跳过单引号
                            }
                        }
                    } else {
                        break;
                    }
                }
            } else if prefix_c == 'o' || prefix_c == 'O' {
                has_prefix = true;
                self.advance(); // 跳过 o/O
                                // 扫描八进制数字 0-7
                loop {
                    let c = self.peek(0);
                    if c >= '0' && c <= '7' {
                        self.advance();
                        // 检查数字分隔符
                        if self.peek(0) == '\'' && self.peek(1) >= '0' && self.peek(1) <= '7' {
                            self.advance(); // 跳过单引号
                        }
                    } else {
                        break;
                    }
                }
            } else if prefix_c == 'b' || prefix_c == 'B' {
                has_prefix = true;
                self.advance(); // 跳过 b/B
                                // 扫描二进制数字 0-1
                loop {
                    let c = self.peek(0);
                    if c == '0' || c == '1' {
                        self.advance();
                        // 检查数字分隔符
                        if self.peek(0) == '\'' && (self.peek(1) == '0' || self.peek(1) == '1') {
                            self.advance(); // 跳过单引号
                        }
                    } else {
                        break;
                    }
                }
            }
        }

        // 整数前缀后不检查小数点
        if !has_prefix {
            // 检查小数点
            if self.peek(0) == '.' && self.peek(1) >= '0' && self.peek(1) <= '9' {
                has_dot = true;
                self.advance(); // 跳过小数点

                // 扫描小数部分
                while self.peek(0) >= '0' && self.peek(0) <= '9' {
                    self.advance();

                    // 检查数字分隔符
                    if self.peek(0) == '\'' && self.peek(1) >= '0' && self.peek(1) <= '9' {
                        self.advance(); // 跳过单引号
                    }
                }
            }

            // 检查科学记数法指数部分（e/E + 可选正负号 + 数字）
            if self.peek(0) == 'e' || self.peek(0) == 'E' {
                let next = self.peek(1);
                if (next >= '0' && next <= '9') || next == '+' || next == '-' {
                    has_dot = true; // 科学记数法视为小数
                    self.advance(); // 跳过 e/E
                                    // 跳过可选的正负号
                    if self.peek(0) == '+' || self.peek(0) == '-' {
                        self.advance();
                    }
                    // 扫描指数数字（至少一位）
                    while self.peek(0) >= '0' && self.peek(0) <= '9' {
                        self.advance();
                    }
                }
            }
        }

        // 检查类型后缀
        if self.peek(0) == '_' {
            self.advance(); // 跳过下划线

            // 扫描后缀名称
            let suffix_start = self.pos;
            loop {
                let c = self.peek(0);
                if (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') {
                    self.advance();
                } else {
                    break;
                }
            }
            let suffix = &self.source[suffix_start..self.pos];

            // 如果有浮点后缀，即使没有小数点也认为是小数
            if suffix == "f32" || suffix == "f64" {
                has_dot = true;
            }
        }

        self.make_token(if has_dot {
            TokenType::Decimal
        } else {
            TokenType::Integral
        })
    }

    fn scan_symbol(&mut self) -> Token {
        // 尝试匹配最长的符号
        let mut candidate = String::new();
        let mut max_match_len = 0;

        // 最多尝试4个字符的组合
        for i in 0..4 {
            if self.is_at_end() {
                break;
            }
            let cp = self.peek(i);
            if (cp as u32) > 127 {
                break;
            } // 非 ASCII，不是合法符号字符
            candidate.push(cp);
            if lexeme::SYMBOLS_LIST.is_contained(&candidate) {
                max_match_len = i + 1;
            }
        }

        // 如果找到了匹配的符号，前进相应的长度
        if max_match_len > 0 {
            for _ in 0..max_match_len {
                self.advance();
            }
            let token = self.make_token(TokenType::Symbol);
            // @ 后（跳过空白）紧跟 [ 时，进入属性列表
            if token.is_match("@", TokenType::Symbol) {
                let mut offset = 0;
                loop {
                    let nc = self.peek(offset);
                    if nc == ' ' || nc == '\t' || nc == '\r' {
                        offset += 1;
                        continue;
                    }
                    if nc == '[' {
                        self.in_attribute_list = true;
                    }
                    break;
                }
            }
            // ] 时，如果当前在属性列表中，则退出
            else if token.is_match("]", TokenType::Symbol) && self.in_attribute_list {
                self.in_attribute_list = false;
            }
            // #* 时，进入块注释
            else if token.is_match("#*", TokenType::Symbol) {
                self.in_block_comment = true;
            }
            // ## 时，进入单行注释
            else if token.is_match("##", TokenType::Symbol) {
                self.in_line_comment = true;
            }
            return token;
        }

        // 如果没有匹配，前进一个字符并返回Unknown
        self.advance();
        self.make_token(TokenType::Unknown)
    }

    // 扫描 #* ... *# 块注释的内容部分（#* 和 *# 本身已作为 Symbol 返回）
    fn scan_block_comment_content(&mut self) -> Token {
        while !self.is_at_end() {
            if self.peek(0) == '*' && self.peek(1) == '#' {
                // 不消费 *#，留给下一次 scan_symbol() 处理
                self.in_block_comment = false;
                return self.make_token(TokenType::Comment);
            }
            self.advance();
        }
        self.in_block_comment = false;
        self.make_token(TokenType::Comment)
    }

    // 扫描 ## 单行注释的内容部分（## 本身已作为 Symbol 返回）
    fn scan_line_comment_content(&mut self) -> Token {
        while !self.is_at_end() {
            if self.peek(0) == '\n' {
                self.in_line_comment = false;
                return self.make_token(TokenType::Comment);
            }
            self.advance();
        }
        self.in_line_comment = false;
        self.make_token(TokenType::Comment)
    }

    pub fn scan_token(&mut self) -> Token {
        // 如果在块注释中，扫描注释内容
        if self.in_block_comment {
            self.start_pos = self.pos;
            self.start_line = self.line;
            self.start_column = self.column;
            return self.scan_block_comment_content();
        }

        // 如果在单行注释中，扫描到行尾
        if self.in_line_comment {
            self.start_pos = self.pos;
            self.start_line = self.line;
            self.start_column = self.column;
            return self.scan_line_comment_content();
        }

        self.skip_whitespace();

        self.start_pos = self.pos;
        self.start_line = self.line;
        self.start_column = self.column;

        if self.is_at_end() {
            return self.make_token(TokenType::EndOfFile);
        }

        let c = self.peek(0);

        if c == '\n' {
            self.advance();
            return self.make_token(TokenType::NewLine);
        }

        if c == 'R' && self.peek(1) == '"' {
            return self.scan_raw_string();
        }

        if c == '"' {
            return self.scan_string();
        }

        if c == '\'' {
            return self.scan_char();
        }

        // 标识符：字母/下划线/$/非 ASCII 码点
        if (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' || c == '$' || (c as u32) > 127 {
            return self.scan_identifier();
        }

        if c >= '0' && c <= '9' {
            return self.scan_number();
        }

        // 处理符号
        self.scan_symbol()
    }

    pub fn next_token(&mut self) -> Token {
        let token = self.scan_token();
        if token.token_type != TokenType::NewLine {
            self.prev_token = self.last_token.clone();
            self.last_token = token.clone();
        }
        token
    }

    pub fn all_tokens(&mut self) -> Vec<Token> {
        self.reset();

        let mut tokens: Vec<Token> = Vec::new();
        while !self.is_at_end() {
            let token = self.next_token();
            tokens.push(token);
        }

        // 追加显式 EOF token（语法分析器需要它来完成顶层规则）
        tokens.push(Token::new(
            TokenType::EndOfFile,
            String::new(),
            self.line,
            self.column,
            self.pos,
        ));

        tokens
    }
}

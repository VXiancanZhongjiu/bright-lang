use std::fmt;

// ──── TokenType 枚举 ────
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenType {
    Keyword,
    Builtin,
    BuiltinObject,
    Identifier,
    Symbol,
    Attribute,
    MacroInstruction,
    MacroInstance,
    Integral,
    Decimal,
    String,
    RawString,
    Char,
    Comment,
    NewLine,
    EndOfFile,
    Unknown,
}

impl TokenType {
    pub fn type_to_string(self) -> &'static str {
        match self {
            TokenType::Keyword => "Keyword",
            TokenType::Builtin => "Builtin",
            TokenType::BuiltinObject => "BuiltinObject",
            TokenType::Identifier => "Identifier",
            TokenType::Symbol => "Symbol",
            TokenType::Attribute => "Attribute",
            TokenType::MacroInstruction => "MacroInstruction",
            TokenType::MacroInstance => "MacroInstance",
            TokenType::Integral => "Integral",
            TokenType::Decimal => "Decimal",
            TokenType::String => "String",
            TokenType::RawString => "RawString",
            TokenType::Char => "Char",
            TokenType::Comment => "Comment",
            TokenType::NewLine => "NewLine",
            TokenType::EndOfFile => "EndOfFile",
            TokenType::Unknown => "Unknown",
        }
    }
}

// ──── Token 结构体 ────
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub token_type: TokenType,
    pub lexeme: String,
    pub id: Option<usize>,
    pub line: usize,
    pub column: usize,
    pub position: usize,
}

impl Token {
    pub fn new(
        token_type: TokenType,
        lexeme: String,
        line: usize,
        column: usize,
        position: usize,
    ) -> Self {
        let id = if !lexeme.is_empty() {
            let sv: &str = &lexeme;
            match token_type {
                TokenType::Keyword => super::lexeme::KEYWORDS_LIST.id(sv),
                TokenType::Builtin => super::lexeme::BUILTINS_LIST.id(sv),
                TokenType::BuiltinObject => super::lexeme::BUILTIN_OBJECTS_LIST.id(sv),
                TokenType::Symbol => super::lexeme::SYMBOLS_LIST.id(sv),
                TokenType::Attribute => super::lexeme::ATTRIBUTES_LIST.id(sv),
                TokenType::MacroInstruction => {
                    // 去掉开头的 '#' 再查
                    let name = if sv.starts_with('#') { &sv[1..] } else { sv };
                    super::lexeme::INSTRUCTION_MACROS_LIST.id(name)
                }
                _ => None,
            }
        } else {
            None
        };

        Token {
            token_type,
            lexeme,
            id,
            line,
            column,
            position,
        }
    }

    pub fn default_token() -> Self {
        Token {
            token_type: TokenType::Unknown,
            lexeme: String::new(),
            id: None,
            line: 1,
            column: 1,
            position: 0,
        }
    }

    pub fn to_format(&self) -> String {
        if self.token_type == TokenType::NewLine {
            return String::new();
        }
        let id_str = match self.id {
            Some(v) => v.to_string(),
            None => "null".to_string(),
        };
        format!(
            "{:<25}|{:>20}, {:<10}({:>4}:{:<4})",
            self.lexeme,
            TokenType::type_to_string(self.token_type),
            id_str,
            self.line,
            self.column
        )
    }

    pub fn is_match(&self, s: &str, token_type: TokenType) -> bool {
        self.lexeme == s && self.token_type == token_type
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_format())
    }
}

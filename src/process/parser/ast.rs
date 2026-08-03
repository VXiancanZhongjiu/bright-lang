// ──── 循环下降解析器 — AST 节点定义 ────
// 核心理念：
//   1. 用 while 循环代替递归调用 — 循环下降而非递归下降
//   2. 用检查点 + 消费计数检测左递归和无效解析
//   3. 每次模拟"递归"：如果消费了 token → 正确解析，继续推进
//      如果消费为 0 且回到初始状态 → 左递归/无匹配，回溯到检查点，换路径

use std::fmt;

// ──── AST 节点定义 ────

/// 函数参数
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub param_type: Type,
}

/// 类型（当前简化为标识符）
#[derive(Debug, Clone)]
pub struct Type {
    pub name: String,
}

/// AST 节点枚举
#[derive(Debug, Clone)]
pub enum ASTNode {
    /// 程序根节点
    Program(Vec<ASTNode>),

    /// 变量声明：$var ($mut)? name (: Type)? (= expr)? ;
    VariableDecl {
        name: String,
        is_mut: bool,
        var_type: Option<Type>,
        init: Option<Box<ASTNode>>,
    },

    /// 常量声明：$final name (: Type)? = expr ;
    FinalDecl {
        name: String,
        var_type: Option<Type>,
        init: Box<ASTNode>,
    },

    /// 函数声明
    FunctionDecl {
        name: String,
        params: Vec<Param>,
        return_type: Type,
        body: Box<ASTNode>,
    },

    /// 结构体声明
    StructDecl {
        name: String,
        body: Box<ASTNode>,
    },

    /// 特质声明
    TraitDecl {
        name: String,
        body: Box<ASTNode>,
    },

    /// 模块声明
    ModuleDecl {
        name: String,
        body: Box<ASTNode>,
    },

    /// impl 块
    ImplDecl {
        struct_name: String,
        body: Box<ASTNode>,
    },

    /// 类型别名
    TypeAlias {
        name: String,
        aliased_type: Type,
    },

    /// 代码块
    Block(Vec<ASTNode>),

    /// if 语句
    IfStmt {
        condition: Box<ASTNode>,
        then_branch: Box<ASTNode>,
        else_branch: Option<Box<ASTNode>>,
    },

    /// loop 语句
    LoopStmt {
        body: Box<ASTNode>,
    },

    /// 赋值表达式：name = expr
    AssignExpr {
        target: String,
        value: Box<ASTNode>,
    },

    /// 移动表达式：name <- expr
    MoveExpr {
        target: String,
        value: Box<ASTNode>,
    },

    /// 二元表达式
    BinaryExpr {
        op: String,
        left: Box<ASTNode>,
        right: Box<ASTNode>,
    },

    /// 一元前缀表达式
    UnaryExpr {
        op: String,
        operand: Box<ASTNode>,
    },

    /// 函数调用
    CallExpr {
        callee: Box<ASTNode>,
        args: Vec<ASTNode>,
    },

    /// 字段访问：expr.field
    FieldAccess {
        object: Box<ASTNode>,
        field: String,
    },

    /// 标识符
    Identifier(String),

    /// 整数字面量
    IntegerLiteral(String),

    /// 小数字面量
    DecimalLiteral(String),

    /// 字符串字面量
    StringLiteral(String),

    /// 字符字面量
    CharLiteral(String),

    /// return 语句
    ReturnStmt(Option<Box<ASTNode>>),

    /// break 语句
    BreakStmt,

    /// continue 语句
    ContinueStmt,

    /// defer 语句
    DeferStmt(Box<ASTNode>),

    /// 表达式语句（以分号结尾的表达式）
    ExprStmt(Box<ASTNode>),
}

// ──── 解析错误 ────

#[derive(Debug, Clone)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "解析错误: {}，在行 {}，列 {}",
            self.message, self.line, self.column
        )
    }
}

// ──── 运算符优先级（Pratt 解析用） ────

/// 获取二元运算符的优先级（数值越大优先级越高）
pub fn binary_precedence(op: &str) -> Option<(u8, u8)> {
    // 返回 (左结合优先级, 右结合优先级)
    match op {
        "=" | ":=" => Some((1, 1)),    // 赋值（右结合，但 Pratt 中用相同值处理）
        "?=" => Some((1, 1)),
        "||" => Some((2, 2)),
        "&&" => Some((3, 3)),
        "==" | "!=" => Some((4, 4)),
        "<" | ">" | "<=" | ">=" => Some((5, 5)),
        "|"  => Some((6, 6)),
        "^"  => Some((7, 7)),
        "&"  => Some((8, 8)),
        "<<" | ">>" | "<<<" | ">>>" => Some((9, 9)),
        "+" | "-" => Some((10, 10)),
        "*" | "/" | "//" | "%" => Some((11, 11)),
        "**" => Some((12, 12)),
        ".." | "..=" | "..<" => Some((0, 0)),  // 范围运算符
        _ => None,
    }
}

/// 获取一元前缀运算符的优先级
pub fn unary_precedence(_op: &str) -> u8 {
    13 // 一元运算符比所有二元运算符优先级高
}

// ──── 循环下降解析器 — 基础解析引擎 ────

use super::ast::*;
use crate::process::lexer::token::{Token, TokenType};
use std::collections::HashMap;

// ──── 越界时返回的默认 EOF token（current() 和 peek() 共享） ────

static DEFAULT_TOKEN: std::sync::LazyLock<Token> = std::sync::LazyLock::new(|| Token {
    token_type: TokenType::EndOfFile,
    lexeme: String::new(),
    id: None,
    line: 0,
    column: 0,
    position: 0,
});

// ──── 左递归自动处理上下文 ────

/// 左递归自动处理上下文
///
/// 使用 Warth 的"种子增长"（growing the seed）算法：
/// - `active`：当前活跃的解析帧栈，(规则名, 起始位置)，用于检测左递归
/// - `seeds`：每个规则的当前种子，(规则名, 起始位置) → Some((AST节点, 结束位置)) 或 None（尚未种下）
///
/// 当检测到同规则、同位置被重复调用且未消费 token → 左递归 → 用种子增长策略自动处理
#[derive(Default)]
#[allow(dead_code)]
struct LeftRecCtx {
    /// 种子表：key=(规则名, 起始位置), value=当前最佳结果
    seeds: HashMap<(&'static str, usize), Option<(ASTNode, usize)>>,
    /// 活跃帧栈：用于检测左递归
    active: Vec<(&'static str, usize)>,
}

// ──── 解析器结构体 ────

pub struct Parser {
    /// 过滤后的 token 流（不含 Comment、NewLine）
    tokens: Vec<Token>,
    /// 当前位置
    pub(crate) pos: usize,
    /// 解析错误列表
    pub errors: Vec<ParseError>,
    /// 左递归处理上下文
    #[allow(dead_code)]
    lr_ctx: LeftRecCtx,
}

impl Parser {
    // ──── 构造器 ────

    /// 从原始 token 流创建解析器，自动过滤注释和换行
    pub fn new(tokens: &[Token]) -> Self {
        let filtered: Vec<Token> = tokens
            .iter()
            .filter(|t| {
                t.token_type != TokenType::Comment && t.token_type != TokenType::NewLine
            })
            .cloned()
            .collect();

        Parser {
            tokens: filtered,
            pos: 0,
            errors: Vec::new(),
            lr_ctx: LeftRecCtx::default(),
        }
    }

    // ──── 辅助方法 ────

    /// 当前 token（越界时返回 EOF）
    pub(crate) fn current(&self) -> &Token {
        if self.pos < self.tokens.len() {
            &self.tokens[self.pos]
        } else {
            &DEFAULT_TOKEN
        }
    }

    /// 前进一个 token
    pub(crate) fn advance(&mut self) {
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
    }

    /// 保存检查点：返回 (当前位置, 当前错误数)，用于回溯时同时回滚位置和错误
    pub(crate) fn checkpoint(&self) -> (usize, usize) {
        (self.pos, self.errors.len())
    }

    /// 恢复到检查点：回退位置，并截断在此期间记录的错误
    pub(crate) fn restore(&mut self, (pos, err_len): (usize, usize)) {
        self.pos = pos;
        self.errors.truncate(err_len);
    }

    /// 错误同步：跳过无法识别的 token，直到遇到可靠的恢复点
    /// 恢复点包括：声明/语句开头的 Builtin、块结束 `}`、语句结束 `;`、EOF
    pub(crate) fn synchronize(&mut self) {
        while !self.is_at_end() {
            let t = self.current();

            // 恢复点：声明/语句开头的 Builtin
            if t.token_type == TokenType::Builtin {
                let name = t.lexeme.as_str();
                if matches!(
                    name,
                    "var" | "final" | "fn" | "struct" | "trait"
                        | "module" | "impl" | "type" | "if" | "loop"
                        | "return" | "break" | "continue" | "defer"
                        | "else" | "use" | "export"
                ) {
                    break;
                }
            }

            // 恢复点：块结束、语句结束、块开始符号
            if t.token_type == TokenType::Symbol {
                let sym = t.lexeme.as_str();
                if sym == "}" || sym == ";" || sym == "{" {
                    break;
                }
            }

            // EOF 自然是恢复点
            if t.token_type == TokenType::EndOfFile {
                break;
            }

            self.advance();
        }
    }

    /// 检查是否到达文件末尾
    pub(crate) fn is_at_end(&self) -> bool {
        self.current().token_type == TokenType::EndOfFile
    }

    /// 记录解析错误
    pub(crate) fn error(&mut self, message: String) {
        let t = self.current();
        self.errors.push(ParseError {
            message,
            line: t.line,
            column: t.column,
        });
    }

    // ──── Token 匹配辅助方法 ────

    /// 尝试匹配指定类型和词素的 token，成功则消费并返回 true
    fn try_match(&mut self, token_type: TokenType, lexeme: &str) -> bool {
        if self.current().is_match(lexeme, token_type) {
            self.advance();
            true
        } else {
            false
        }
    }

    /// 尝试匹配指定类型的 token，成功则消费并返回 lexeme
    fn try_match_type(&mut self, token_type: TokenType) -> Option<String> {
        if self.current().token_type == token_type {
            let lexeme = self.current().lexeme.clone();
            self.advance();
            Some(lexeme)
        } else {
            None
        }
    }

    /// 尝试匹配 Builtin 类型的 token
    pub(crate) fn try_builtin(&mut self, name: &str) -> bool {
        self.try_match(TokenType::Builtin, name)
    }

    /// 尝试匹配 Symbol 类型的 token
    pub(crate) fn try_symbol(&mut self, sym: &str) -> bool {
        self.try_match(TokenType::Symbol, sym)
    }

    /// 期望匹配指定 token，失败则记录错误
    fn expect_match(&mut self, token_type: TokenType, lexeme: &str, err_msg: &str) -> bool {
        if self.try_match(token_type, lexeme) {
            true
        } else {
            self.error(format!(
                "{}，期望 '{}'，但遇到 '{}'",
                err_msg, lexeme, self.current().lexeme
            ));
            false
        }
    }

    /// 期望匹配 Symbol
    pub(crate) fn expect_symbol(&mut self, sym: &str) -> bool {
        self.expect_match(TokenType::Symbol, sym, &format!("期望符号 '{}'", sym))
    }

    /// 尝试匹配标识符
    pub(crate) fn try_identifier(&mut self) -> Option<String> {
        self.try_match_type(TokenType::Identifier)
    }

    // ──── 类型解析 ────

    /// 解析类型（当前简化为单个标识符）
    pub(crate) fn parse_type(&mut self) -> Option<Type> {
        Some(Type {
            name: self.try_identifier()?,
        })
    }

    // ──── 左递归自动处理 ────

    /// 带左递归自动处理的解析入口
    ///
    /// 使用 Warth 的"种子增长"（growing the seed）算法，自动检测并处理左递归。
    /// 对每条可能存在左递归的规则，用此方法包装实际的解析逻辑即可，
    /// 无需手动对文法做左递归消除。
    ///
    /// # 用法
    ///
    /// ```ignore
    /// fn parse_expr(&mut self) -> Option<ASTNode> {
    ///     self.parse_with_left_recursion("expr", |p| p.parse_expr_inner())
    /// }
    /// ```
    ///
    /// # 工作流程
    ///
    /// 1. 检测左递归：同规则、同起始位置出现在活跃栈中 → 返回当前种子
    /// 2. 种子增长循环：从非左递归分支获取初始种子，然后用左递归分支反复尝试增长，
    ///    直到消费的 token 数不再增加
    /// 3. 返回最终（最长匹配）结果
    ///
    /// # 局限性
    ///
    /// - 直接左递归（A → A α | β）完全支持
    /// - 间接左递归（A → B α, B → A β）基本支持，复杂情况需额外测试
    /// - 隐藏左递归（A → α A β，其中 α 可为空）不在处理范围内，需文法层面消除
    #[allow(dead_code)]
    pub(crate) fn parse_with_left_recursion<F>(
        &mut self,
        name: &'static str,
        parse_fn: F,
    ) -> Option<ASTNode>
    where
        F: Fn(&mut Self) -> Option<ASTNode>,
    {
        let start_pos = self.pos;

        // 1. 检测左递归：同规则、同起始位置 → 返回当前种子供调用者继续匹配
        if self.lr_ctx.active.contains(&(name, start_pos)) {
            return match self.lr_ctx.seeds.get(&(name, start_pos)) {
                Some(Some((node, end_pos))) => {
                    self.pos = *end_pos;
                    Some(node.clone())
                }
                _ => None, // 还没有种子，左递归分支失败，迫使调用者走非左递归分支
            };
        }

        // 2. 标记当前帧为活跃
        self.lr_ctx.active.push((name, start_pos));

        // 3. 种子增长循环
        let mut best: Option<(ASTNode, usize)> = None;

        loop {
            // 3a. 保存检查点（用于回滚无增长的尝试）
            let (pos_cp, err_cp) = self.checkpoint();

            // 3b. 将当前最佳结果写入种子表，供递归调用读取
            self.lr_ctx
                .seeds
                .insert((name, start_pos), best.clone());

            // 3c. 每次从起始位置重新尝试（种子通过左递归检测分支返回）
            self.pos = start_pos;

            match parse_fn(self) {
                Some(node) => {
                    let new_pos = self.pos;
                    // 3d. 判断本轮是否有增长（消费了更多 token）
                    let grew = match &best {
                        None => true, // 第一次成功即算增长
                        Some((_, old_end)) => new_pos > *old_end,
                    };

                    if grew {
                        best = Some((node, new_pos));
                        // 增长成功，不恢复检查点（保留本轮的错误记录），继续尝试增长
                    } else {
                        // 未增长，回滚到本轮检查点，结束循环
                        self.restore((pos_cp, err_cp));
                        break;
                    }
                }
                None => {
                    // 本轮解析失败，回滚，结束循环
                    self.restore((pos_cp, err_cp));
                    break;
                }
            }
        }

        // 4. 清理：从活跃栈和种子表中移除当前规则
        self.lr_ctx
            .active
            .retain(|(n, p)| *n != name || *p != start_pos);
        self.lr_ctx.seeds.remove(&(name, start_pos));

        // 5. 返回最佳结果
        best.map(|(node, end_pos)| {
            self.pos = end_pos;
            node
        })
    }

    // ──── 表达式语句：以分号结尾的表达式 ────

    pub(crate) fn parse_expression_stmt(&mut self) -> Option<ASTNode> {
        let expr = self.parse_expression()?;
        self.try_symbol(";");
        Some(expr)
    }

    // ──── 表达式解析（Pratt 解析 — 天然循环驱动） ────

    /// 解析表达式入口
    pub fn parse_expression(&mut self) -> Option<ASTNode> {
        self.parse_expr_with_min_bp(0)
    }

    /// Pratt 解析核心：循环驱动的表达式解析
    /// min_bp：当前允许的最小绑定力（优先级）
    fn parse_expr_with_min_bp(&mut self, min_bp: u8) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        // ──── 前缀表达式（前缀运算符 or 原子表达式） ────
        let mut left = self.parse_prefix()?;

        // ──── 主循环：后置运算符 + 中缀运算符 ────
        loop {
            // ──── 后置运算符：始终优先消费，无需优先级检查 ────

            // 函数调用：expr(args)
            if self.current().is_match("(", TokenType::Symbol) {
                self.advance(); // 消费 '('
                let mut args = Vec::new();
                if !self.current().is_match(")", TokenType::Symbol) {
                    loop {
                        match self.parse_expression() {
                            Some(arg) => args.push(arg),
                            None => break,
                        }
                        if !self.try_symbol(",") {
                            break;
                        }
                    }
                }
                self.expect_symbol(")");
                left = ASTNode::CallExpr {
                    callee: Box::new(left),
                    args,
                };
                continue;
            }

            // 字段访问：expr.field
            if self.current().is_match(".", TokenType::Symbol) {
                self.advance(); // 消费 '.'
                let field = match self.try_identifier() {
                    Some(f) => f,
                    None => {
                        self.error("字段访问缺少字段名".to_string());
                        self.restore((pos_cp, err_cp));
                        return None;
                    }
                };
                left = ASTNode::FieldAccess {
                    object: Box::new(left),
                    field,
                };
                continue;
            }

            // ──── 中缀运算符（需要优先级检查） ────

            let op = if self.current().token_type == TokenType::Symbol {
                let lexeme = self.current().lexeme.clone();

                if lexeme == "=" {
                    // 在表达式上下文中，'=' 作为赋值运算符
                    if let Some((l_bp, _)) = binary_precedence(&lexeme) {
                        if l_bp < min_bp {
                            break;
                        }
                    } else {
                        break;
                    }
                } else if lexeme == "<-" {
                    // 移动运算符
                    if 1 < min_bp {
                        break;
                    }
                } else if let Some((l_bp, _)) = binary_precedence(&lexeme) {
                    if l_bp < min_bp {
                        break;
                    }
                } else {
                    break;
                }
                self.advance();
                lexeme
            } else {
                break;
            };

            // 解析右操作数（使用右结合优先级）
            let (_, r_bp) = binary_precedence(&op).unwrap_or((0, 0));
            let right = match self.parse_expr_with_min_bp(r_bp) {
                Some(r) => r,
                None => {
                    self.error(format!("运算符 '{}' 后缺少表达式", op));
                    self.restore((pos_cp, err_cp));
                    return None;
                }
            };

            // 根据运算符类型构建节点
            left = if op == "=" {
                let target = match left {
                    ASTNode::Identifier(name) => name,
                    _ => {
                        self.error("赋值目标必须是标识符".to_string());
                        self.restore((pos_cp, err_cp));
                        return None;
                    }
                };
                ASTNode::AssignExpr {
                    target,
                    value: Box::new(right),
                }
            } else if op == "<-" {
                let target = match left {
                    ASTNode::Identifier(name) => name,
                    _ => {
                        self.error("移动目标必须是标识符".to_string());
                        self.restore((pos_cp, err_cp));
                        return None;
                    }
                };
                ASTNode::MoveExpr {
                    target,
                    value: Box::new(right),
                }
            } else {
                ASTNode::BinaryExpr {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                }
            };
        }

        Some(left)
    }

    /// 解析前缀表达式（原子 or 一元运算符）
    fn parse_prefix(&mut self) -> Option<ASTNode> {
        let t = self.current().clone();

        match &t.token_type {
            // ──── 一元前缀运算符 & 括号/块 ────
            TokenType::Symbol => match t.lexeme.as_str() {
                "-" | "!" | "~" | "&" | "*" => {
                    let op = t.lexeme.clone();
                    self.advance();
                    let operand = self.parse_expr_with_min_bp(unary_precedence(&op))?;
                    Some(ASTNode::UnaryExpr {
                        op,
                        operand: Box::new(operand),
                    })
                }
                "(" => {
                    self.advance(); // 消费 '('
                    let expr = self.parse_expression()?;
                    self.expect_symbol(")");
                    Some(expr)
                }
                "{" => self.parse_block(),
                _ => {
                    self.error(format!("意外的符号 '{}'，期望表达式", t.lexeme));
                    None
                }
            },

            // ──── 原子表达式 ────
            TokenType::Identifier => {
                let name = t.lexeme.clone();
                self.advance();
                Some(ASTNode::Identifier(name))
            }

            TokenType::Integral => {
                let lexeme = t.lexeme.clone();
                self.advance();
                Some(ASTNode::IntegerLiteral(lexeme))
            }

            TokenType::Decimal => {
                let lexeme = t.lexeme.clone();
                self.advance();
                Some(ASTNode::DecimalLiteral(lexeme))
            }

            TokenType::String => {
                let lexeme = t.lexeme.clone();
                self.advance();
                Some(ASTNode::StringLiteral(lexeme))
            }

            TokenType::Char => {
                let lexeme = t.lexeme.clone();
                self.advance();
                Some(ASTNode::CharLiteral(lexeme))
            }

            // Builtin / BuiltinObject 可能出现在表达式位置（如 self、Self、Ptr、Ref 等）
            TokenType::Builtin | TokenType::BuiltinObject => {
                let name = t.lexeme.clone();
                self.advance();
                Some(ASTNode::Identifier(name))
            }

            _ => {
                self.error(format!("意外的 token: '{}'，期望表达式", t.lexeme));
                None
            }
        }
    }
}

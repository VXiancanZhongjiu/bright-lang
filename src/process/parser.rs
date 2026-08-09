//! 语法分析模块
//!
//! - `earley` — Earley 解析引擎（Leo + nullable 优化）
//! - `grammar` — Bright 语言完整语法定义（调校语法只需改此文件）
//! - `ast` / `display` — AST 节点定义与树形输出

pub mod ast;
pub mod display;
pub mod earley;
pub mod grammar;

use crate::process::lexer::token::{Token, TokenType};
use ast::{ASTNode, Diagnostic};

/// 从 token 流解析 Bright 语言，返回 (AST 根节点, 诊断列表)
///
/// 使用 Earley 解析引擎 + Bright 语法定义。
/// 自动过滤 Comment 和 NewLine token。
pub fn parse(tokens: &[Token]) -> (ASTNode, Vec<Diagnostic>) {
    let filtered: Vec<Token> = tokens
        .iter()
        .filter(|t| t.token_type != TokenType::Comment && t.token_type != TokenType::NewLine)
        .cloned()
        .collect();

    let g = grammar::make_bright_grammar();
    let mut parser = earley::EarleyParser::new(&g);
    parser.parse(&filtered)
}

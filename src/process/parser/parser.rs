// ──── 循环下降解析器 — 声明与语句解析 ────

use super::ast::*;
use super::basic_parser::Parser;
use crate::process::lexer::token::{Token, TokenType};

impl Parser {
    // ──── 核心：循环下降解析 — 主入口 ────

    /// 解析整个程序
    /// 通过首 token 直接路由到对应解析方法，避免 O(n×m) 线性回溯
    pub fn parse_program(&mut self) -> ASTNode {
        let mut declarations: Vec<ASTNode> = Vec::new();

        while !self.is_at_end() {
            let (pos_cp, _) = self.checkpoint();

            // ──── 首 token 路由：根据 Builtin 关键字直接定位 ────
            if self.current().token_type == TokenType::Builtin {
                let keyword = self.current().lexeme.clone();
                let node = match keyword.as_str() {
                    // 仅顶层合法的声明
                    "fn"     => self.try_function_decl(),
                    "struct" => self.try_struct_decl(),
                    "trait"  => self.try_trait_decl(),
                    "module" => self.try_module_decl(),
                    "impl"   => self.try_impl_decl(),
                    "type"   => self.try_type_alias(),
                    // 顶层与块级共享的语句/声明
                    "var" | "final" | "if" | "loop"
                        | "return" | "break" | "continue" | "defer" => {
                        self.parse_statement()
                    }
                    _ => None,
                };
                if let Some(n) = node {
                    declarations.push(n);
                } else {
                    let t = self.current().clone();
                    self.error(format!(
                        "无法识别的顶层语法（行 {}，列 {}），附近 token: '{}'",
                        t.line, t.column, t.lexeme
                    ));
                    self.synchronize();
                }
            } else {
                // 非 Builtin 开头 — 顶层不允许裸表达式
                let t = self.current().clone();
                self.error(format!(
                    "无法识别的顶层语法（行 {}，列 {}），附近 token: '{}'",
                    t.line, t.column, t.lexeme
                ));
                self.synchronize();
            }

            // 安全阀：防止死循环 — 若本轮未消费任何 token 且同步也未前进，强制跳过一个
            if self.pos == pos_cp && !self.is_at_end() {
                self.advance();
            }
        }

        ASTNode::Program(declarations)
    }

    // ──── 语句解析（块级与顶层共享） ────

    /// 解析单条语句，供 parse_block 和 parse_program 复用
    fn parse_statement(&mut self) -> Option<ASTNode> {
        // return 语句
        if self.try_builtin("return") {
            let expr = if self.current().is_match(";", TokenType::Symbol)
                || self.current().is_match("}", TokenType::Symbol)
            {
                None
            } else {
                self.parse_expression().map(Box::new)
            };
            self.try_symbol(";");
            return Some(ASTNode::ReturnStmt(expr));
        }
        // break 语句
        if self.try_builtin("break") {
            self.try_symbol(";");
            return Some(ASTNode::BreakStmt);
        }
        // continue 语句
        if self.try_builtin("continue") {
            self.try_symbol(";");
            return Some(ASTNode::ContinueStmt);
        }
        // defer 语句
        if self.try_builtin("defer") {
            if let Some(expr) = self.parse_expression() {
                return Some(ASTNode::DeferStmt(Box::new(expr)));
            }
            self.error("defer 语句缺少表达式".to_string());
            self.synchronize();
            return None;
        }
        // 变量声明
        if let Some(node) = self.try_variable_decl() {
            return Some(node);
        }
        // 常量声明
        if let Some(node) = self.try_final_decl() {
            return Some(node);
        }
        // if 语句
        if let Some(node) = self.try_if_stmt() {
            return Some(node);
        }
        // loop 语句
        if let Some(node) = self.try_loop_stmt() {
            return Some(node);
        }
        // 表达式语句（赋值、函数调用等）
        if let Some(expr) = self.parse_expression_stmt() {
            return Some(ASTNode::ExprStmt(Box::new(expr)));
        }
        None
    }

    // ──── 变量声明：$var ($mut)? name (: Type)? (= expr)? ;? ────

    fn try_variable_decl(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("var") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        // 可选 $mut
        let is_mut = self.try_builtin("mut");

        // 必须有一个标识符
        let name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error("变量声明缺少标识符".to_string());
                self.synchronize();
                return None;
            }
        };

        // 可选类型注解 : Type
        let var_type = if self.try_symbol(":") {
            self.parse_type()
        } else {
            None
        };

        // 可选初始化 = expr
        let init = if self.try_symbol("=") {
            match self.parse_expression() {
                Some(expr) => Some(Box::new(expr)),
                None => {
                    self.error("变量初始化表达式无效".to_string());
                    None
                }
            }
        } else {
            None
        };

        self.try_symbol(";");

        Some(ASTNode::VariableDecl {
            name,
            is_mut,
            var_type,
            init,
        })
    }

    // ──── 常量声明：$final name (: Type)? = expr ; ────

    fn try_final_decl(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("final") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error("常量声明缺少标识符".to_string());
                self.synchronize();
                return None;
            }
        };

        let var_type = if self.try_symbol(":") {
            self.parse_type()
        } else {
            None
        };

        // 常量必须初始化
        if !self.try_symbol("=") {
            self.error("常量声明缺少初始化表达式".to_string());
            self.synchronize();
            return None;
        }

        let init = match self.parse_expression() {
            Some(expr) => Box::new(expr),
            None => {
                self.error("常量初始化表达式无效".to_string());
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(ASTNode::FinalDecl {
            name,
            var_type,
            init,
        })
    }

    // ──── 函数声明：$fn name (params) -> Type { body } ────

    fn try_function_decl(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("fn") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error("函数声明缺少函数名".to_string());
                self.synchronize();
                return None;
            }
        };

        // 参数列表
        let params = match self.parse_params() {
            Some(p) => p,
            None => {
                // parse_params 内部已处理错误和同步
                return None;
            }
        };

        // 返回类型
        if !self.try_symbol("->") {
            self.error("函数声明缺少返回类型（期望 '->'）".to_string());
            self.synchronize();
            return None;
        }

        let return_type = match self.parse_type() {
            Some(t) => t,
            None => {
                self.error("函数声明缺少返回类型".to_string());
                self.synchronize();
                return None;
            }
        };

        // 函数体（代码块）
        let body = match self.parse_block() {
            Some(b) => Box::new(b),
            None => {
                self.error("函数声明缺少函数体".to_string());
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(ASTNode::FunctionDecl {
            name,
            params,
            return_type,
            body,
        })
    }

    /// 解析参数列表：(param, param, ...)
    fn parse_params(&mut self) -> Option<Vec<Param>> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_symbol("(") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        // "(" 已消费 — 进入"已提交"模式，后续错误不回溯关键字，直接同步
        let mut params = Vec::new();

        // 空参数列表
        if self.try_symbol(")") {
            return Some(params);
        }

        loop {
            let name = match self.try_identifier() {
                Some(n) => n,
                None => {
                    self.error("参数缺少名称".to_string());
                    self.synchronize();
                    return None;
                }
            };

            if !self.expect_symbol(":") {
                self.synchronize();
                return None;
            }

            let param_type = match self.parse_type() {
                Some(t) => t,
                None => {
                    self.error("参数缺少类型".to_string());
                    self.synchronize();
                    return None;
                }
            };

            params.push(Param { name, param_type });

            if !self.try_symbol(",") {
                break;
            }
        }

        if !self.expect_symbol(")") {
            self.synchronize();
            return None;
        }

        Some(params)
    }

    // ──── 通用：keyword + name + block 声明 ────

    /// 解析形如 `$keyword name { body }` 的声明（struct/trait/module 共享）
    fn parse_named_block_decl(
        &mut self,
        keyword: &str,
        make_node: fn(String, Box<ASTNode>) -> ASTNode,
    ) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin(keyword) {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error(format!("{} 声明缺少名称", keyword));
                self.synchronize();
                return None;
            }
        };

        let body = match self.parse_block() {
            Some(b) => Box::new(b),
            None => {
                self.error(format!("{} 声明缺少主体", keyword));
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(make_node(name, body))
    }

    // ──── 结构体声明：$struct name { body } ────

    fn try_struct_decl(&mut self) -> Option<ASTNode> {
        self.parse_named_block_decl("struct", |name, body| ASTNode::StructDecl { name, body })
    }

    // ──── 特质声明：$trait name { body } ────

    fn try_trait_decl(&mut self) -> Option<ASTNode> {
        self.parse_named_block_decl("trait", |name, body| ASTNode::TraitDecl { name, body })
    }

    // ──── 模块声明：$module name { body } ────

    fn try_module_decl(&mut self) -> Option<ASTNode> {
        self.parse_named_block_decl("module", |name, body| ASTNode::ModuleDecl { name, body })
    }

    // ──── impl 声明：$impl StructName { body } ────

    fn try_impl_decl(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("impl") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let struct_name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error("impl 声明缺少结构体名称".to_string());
                self.synchronize();
                return None;
            }
        };

        let body = match self.parse_block() {
            Some(b) => Box::new(b),
            None => {
                self.error("impl 声明缺少主体".to_string());
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(ASTNode::ImplDecl { struct_name, body })
    }

    // ──── 类型别名：$type name = Type ; ────

    fn try_type_alias(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("type") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let name = match self.try_identifier() {
            Some(n) => n,
            None => {
                self.error("类型别名缺少名称".to_string());
                self.synchronize();
                return None;
            }
        };

        if !self.try_symbol("=") {
            self.error("类型别名缺少 '='".to_string());
            self.synchronize();
            return None;
        }

        let aliased_type = match self.parse_type() {
            Some(t) => t,
            None => {
                self.error("类型别名缺少目标类型".to_string());
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(ASTNode::TypeAlias {
            name,
            aliased_type,
        })
    }

    // ──── if 语句：$if condition { body } ($else { body } | $else $if ...)? ────

    fn try_if_stmt(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("if") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        // "if" 已消费 — 后续失败时同步前进，不回退到 if 之前
        let condition = match self.parse_expression() {
            Some(expr) => Box::new(expr),
            None => {
                self.error("if 语句缺少条件表达式".to_string());
                self.synchronize();
                return None;
            }
        };

        let then_branch = match self.parse_block() {
            Some(b) => Box::new(b),
            None => {
                self.error("if 语句缺少代码块".to_string());
                self.synchronize();
                return None;
            }
        };

        // 可选的 else / else if 分支
        let else_branch = if self.try_builtin("else") {
            if self.current().is_match("if", TokenType::Builtin) {
                self.try_if_stmt().map(Box::new)
            } else {
                self.parse_block().map(Box::new)
            }
        } else {
            None
        };

        self.try_symbol(";");

        Some(ASTNode::IfStmt {
            condition,
            then_branch,
            else_branch,
        })
    }

    // ──── loop 语句：$loop { body } ────

    fn try_loop_stmt(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_builtin("loop") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let body = match self.parse_block() {
            Some(b) => Box::new(b),
            None => {
                self.error("loop 语句缺少代码块".to_string());
                self.synchronize();
                return None;
            }
        };

        self.try_symbol(";");

        Some(ASTNode::LoopStmt { body })
    }

    // ──── 代码块：{ statements... } ────

    pub(crate) fn parse_block(&mut self) -> Option<ASTNode> {
        let (pos_cp, err_cp) = self.checkpoint();

        if !self.try_symbol("{") {
            self.restore((pos_cp, err_cp));
            return None;
        }

        let mut statements = Vec::new();

        while !self.is_at_end() && !self.current().is_match("}", TokenType::Symbol) {
            if let Some(stmt) = self.parse_statement() {
                statements.push(stmt);
            } else {
                let t = self.current().clone();
                if t.is_match("}", TokenType::Symbol) {
                    break;
                }
                self.error(format!(
                    "代码块中无法识别的语句（行 {}），附近: '{}'",
                    t.line, t.lexeme
                ));
                let (sync_cp, _) = self.checkpoint();
                self.synchronize();
                if self.pos == sync_cp {
                    self.advance();
                }
            }
        }

        self.expect_symbol("}");

        Some(ASTNode::Block(statements))
    }
}

// ──── 公开 API ────

/// 从 token 流解析，返回 AST 根节点
pub fn parse(tokens: &[Token]) -> (ASTNode, Vec<ParseError>) {
    let mut parser = Parser::new(tokens);
    let ast = parser.parse_program();
    (ast, parser.errors)
}

// ──── 测试 ────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::lexer::token::{Token, TokenType};

    /// 辅助：创建测试用 token
    fn token(tt: TokenType, lex: &str) -> Token {
        Token::new(tt, lex.to_string(), 1, 1, 0)
    }

    fn identifier(name: &str) -> Token {
        token(TokenType::Identifier, name)
    }

    fn symbol(s: &str) -> Token {
        token(TokenType::Symbol, s)
    }

    fn builtin(name: &str) -> Token {
        token(TokenType::Builtin, name)
    }

    fn integral(n: &str) -> Token {
        token(TokenType::Integral, n)
    }

    fn eof() -> Token {
        Token {
            token_type: TokenType::EndOfFile,
            lexeme: String::new(),
            id: None,
            line: 1,
            column: 1,
            position: 0,
        }
    }

    // ──── 测试：变量声明 ────

    #[test]
    fn test_simple_var_decl() {
        let tokens = vec![builtin("var"), identifier("x"), symbol(";"), eof()];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有解析错误: {:?}", errors);
        match &ast {
            ASTNode::Program(decls) => {
                assert_eq!(decls.len(), 1);
                match &decls[0] {
                    ASTNode::VariableDecl {
                        name,
                        is_mut,
                        var_type,
                        init,
                    } => {
                        assert_eq!(name, "x");
                        assert!(!is_mut);
                        assert!(var_type.is_none());
                        assert!(init.is_none());
                    }
                    _ => panic!("期望 VariableDecl"),
                }
            }
            _ => panic!("期望 Program"),
        }
    }

    #[test]
    fn test_var_decl_with_init() {
        let tokens = vec![builtin("var"), identifier("y"), symbol("="), integral("42"), symbol(";"), eof()];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有错误");
        match &ast {
            ASTNode::Program(decls) => {
                assert_eq!(decls.len(), 1);
                match &decls[0] {
                    ASTNode::VariableDecl { name, init, .. } => {
                        assert_eq!(name, "y");
                        assert!(init.is_some());
                    }
                    _ => panic!("期望 VariableDecl"),
                }
            }
            _ => panic!("期望 Program"),
        }
    }

    // ──── 测试：函数声明 ────

    #[test]
    fn test_simple_fn_decl() {
        let tokens = vec![
            builtin("fn"),
            identifier("main"),
            symbol("("),
            symbol(")"),
            symbol("->"),
            identifier("i32"),
            symbol("{"),
            symbol("}"),
            eof(),
        ];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有错误: {:?}", errors);
        match &ast {
            ASTNode::Program(decls) => {
                assert_eq!(decls.len(), 1);
                match &decls[0] {
                    ASTNode::FunctionDecl {
                        name, return_type, ..
                    } => {
                        assert_eq!(name, "main");
                        assert_eq!(return_type.name, "i32");
                    }
                    _ => panic!("期望 FunctionDecl: {:?}", decls[0]),
                }
            }
            _ => panic!("期望 Program"),
        }
    }

    // ──── 测试：二元表达式（在变量初始化中） ────

    #[test]
    fn test_binary_expression_in_var_init() {
        let tokens = vec![
            builtin("var"),
            identifier("result"),
            symbol("="),
            integral("1"),
            symbol("+"),
            integral("2"),
            symbol("*"),
            integral("3"),
            symbol(";"),
            eof(),
        ];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有错误: {:?}", errors);
        match &ast {
            ASTNode::Program(decls) => {
                assert_eq!(decls.len(), 1);
                match &decls[0] {
                    ASTNode::VariableDecl { name, init, .. } => {
                        assert_eq!(name, "result");
                        assert!(init.is_some());
                        if let Some(ref init_expr) = init.as_ref() {
                            match init_expr.as_ref() {
                                ASTNode::BinaryExpr {
                                    op,
                                    left: _,
                                    right,
                                } => {
                                    assert_eq!(op, "+");
                                    match right.as_ref() {
                                        ASTNode::BinaryExpr { op: inner_op, .. } => {
                                            assert_eq!(inner_op, "*");
                                        }
                                        _ => panic!(
                                            "期望内层 BinaryExpr(*), 实际: {:?}",
                                            right
                                        ),
                                    }
                                }
                                _ => panic!("期望 BinaryExpr(+), 实际: {:?}", init_expr),
                            }
                        }
                    }
                    _ => panic!("期望 VariableDecl, 实际: {:?}", decls[0]),
                }
            }
            _ => panic!("期望 Program"),
        }
    }

    // ──── 测试：if 语句 ────

    #[test]
    fn test_if_stmt() {
        let tokens = vec![
            builtin("if"),
            identifier("x"),
            symbol(">"),
            integral("0"),
            symbol("{"),
            builtin("return"),
            identifier("x"),
            symbol(";"),
            symbol("}"),
            eof(),
        ];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有错误: {:?}", errors);
        assert!(matches!(ast, ASTNode::Program(_)));
    }

    // ──── 测试：树形显示 ────

    #[test]
    fn test_tree_display_fn_decl() {
        let tokens = vec![
            builtin("fn"),
            identifier("add"),
            symbol("("),
            identifier("a"),
            symbol(":"),
            identifier("i32"),
            symbol(","),
            identifier("b"),
            symbol(":"),
            identifier("i32"),
            symbol(")"),
            symbol("->"),
            identifier("i32"),
            symbol("{"),
            builtin("return"),
            identifier("a"),
            symbol("+"),
            identifier("b"),
            symbol(";"),
            symbol("}"),
            eof(),
        ];
        let (ast, errors) = parse(&tokens);
        assert!(errors.is_empty(), "不应有错误: {:?}", errors);
        let tree = ast.to_tree_string();
        assert!(tree.contains("Program"), "应包含 Program");
        assert!(tree.contains("FunctionDecl(\"add\")"), "应包含函数名");
        assert!(tree.contains("Param(\"a\")"), "应包含参数 a");
        assert!(tree.contains("Param(\"b\")"), "应包含参数 b");
        assert!(tree.contains("return: Type(\"i32\")"), "应包含返回类型");
        assert!(tree.contains("Block"), "应包含 Block");
        assert!(tree.contains("ReturnStmt"), "应包含 ReturnStmt");
        assert!(tree.contains("BinaryExpr(\"+\")"), "应包含加法表达式");
        println!("=== 树形输出示例 ===");
        println!("{}", tree);
    }

    // ──── 测试：左递归自动处理（parse_with_left_recursion） ────

    /// 测试左递归自动处理：文法 E → E '+' int | int
    /// 输入 "1 + 2 + 3"，期望左结合树 ((1+2)+3)
    #[test]
    fn test_left_recursion_simple() {
        // tokens: 1 + 2 + 3
        let tokens = vec![
            integral("1"),
            symbol("+"),
            integral("2"),
            symbol("+"),
            integral("3"),
            eof(),
        ];
        let mut parser = Parser::new(&tokens);

        // parse_fn 实现文法 E → E '+' int | int
        let result = parser.parse_with_left_recursion("expr", |p| {
            // 分支1（左递归）：E '+' int
            let (pos_cp, err_cp) = p.checkpoint();

            // 尝试左递归调用自己——这里会触发左递归检测
            if let Some(left) = p.parse_with_left_recursion("expr", |_pp| {
                // 这个内部调用永远不会真正执行，
                // 因为 ("expr", start_pos) 已经在 active 栈中
                unreachable!()
            }) {
                // 左递归分支：拿到种子后，尝试匹配 '+' int
                if p.try_symbol("+") {
                    if p.current().token_type == TokenType::Integral {
                        let right = ASTNode::IntegerLiteral(p.current().lexeme.clone());
                        p.advance();
                        return Some(ASTNode::BinaryExpr {
                            op: "+".to_string(),
                            left: Box::new(left),
                            right: Box::new(right),
                        });
                    }
                }
                // 匹配失败，回退
                p.restore((pos_cp, err_cp));
                return None;
            }

            // 分支2（非左递归）：int
            p.restore((pos_cp, err_cp)); // 恢复（因为上面的 left 返回 None）
            if p.current().token_type == TokenType::Integral {
                let node = ASTNode::IntegerLiteral(p.current().lexeme.clone());
                p.advance();
                return Some(node);
            }

            None
        });

        assert!(result.is_some(), "应成功解析左递归表达式");
        let node = result.unwrap();

        // 验证是左结合：(1 + 2) + 3
        match &node {
            ASTNode::BinaryExpr { op, left, right } => {
                assert_eq!(op, "+");
                // right 应为 "3"
                match right.as_ref() {
                    ASTNode::IntegerLiteral(n) => assert_eq!(n, "3"),
                    _ => panic!("期望 IntegerLiteral, 实际: {:?}", right),
                }
                // left 应为 (1 + 2)
                match left.as_ref() {
                    ASTNode::BinaryExpr { op: inner_op, left: ll, right: lr } => {
                        assert_eq!(inner_op, "+");
                        match ll.as_ref() {
                            ASTNode::IntegerLiteral(n) => assert_eq!(n, "1"),
                            _ => panic!("期望 IntegerLiteral(1), 实际: {:?}", ll),
                        }
                        match lr.as_ref() {
                            ASTNode::IntegerLiteral(n) => assert_eq!(n, "2"),
                            _ => panic!("期望 IntegerLiteral(2), 实际: {:?}", lr),
                        }
                    }
                    _ => panic!("期望内层 BinaryExpr, 实际: {:?}", left),
                }
            }
            _ => panic!("期望 BinaryExpr, 实际: {:?}", node),
        }

        // 验证全部 token 已消费
        assert!(parser.is_at_end(), "应消费所有 token");
    }
}

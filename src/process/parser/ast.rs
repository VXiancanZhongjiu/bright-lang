// ──── AST 节点定义 ────

use std::fmt;

// ──── 源码位置 ────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub column: u32,
}

impl Span {
    pub const ZERO: Span = Span { line: 0, column: 0 };
    pub fn new(line: u32, column: u32) -> Self { Span { line, column } }
}

impl Default for Span { fn default() -> Self { Span::ZERO } }

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.column)
    }
}

// ──── 诊断系统 ────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticLevel { Error, Warning, Note }

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub level: DiagnosticLevel,
    pub span: Span,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(line: usize, column: usize, message: String) -> Self {
        Diagnostic { level: DiagnosticLevel::Error, span: Span::new(line as u32, column as u32), message, hint: None }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            DiagnosticLevel::Error => "错误", DiagnosticLevel::Warning => "警告", DiagnosticLevel::Note => "提示",
        };
        write!(f, "{}: {}，在行 {}，列 {}", level, self.message, self.span.line, self.span.column)?;
        if let Some(hint) = &self.hint { write!(f, "（{}）", hint)?; }
        Ok(())
    }
}

// ──── 复合类型 ────

#[derive(Debug, Clone)]
pub struct Param { pub name: String, pub param_type: Type }

#[derive(Debug, Clone)]
pub struct Type { pub name: String /* TODO: add template_args */ }

#[derive(Debug, Clone)]
pub struct TemplateParam { pub name: String, pub is_variadic: bool }

#[derive(Debug, Clone)]
pub struct StructField { pub name: String, pub field_type: Type, pub is_pub: bool }

#[derive(Debug, Clone)]
pub struct EnumField { pub name: String, pub payload: Option<Type> }

#[derive(Debug, Clone)]
pub struct UnionField { pub name: String, pub field_type: Type, pub is_pub: bool }

#[derive(Debug, Clone)]
pub struct MatchArm { pub pattern: Box<ASTNode>, pub body: Box<ASTNode> }

#[derive(Debug, Clone)]
pub struct FnContract { pub require: Option<Box<ASTNode>>, pub ensure: Option<Box<ASTNode>> }

/// 从 AST 子节点切片计算合成 Span（取首个非零子节点的位置）
pub fn span_of(nodes: &[ASTNode]) -> Span {
    for node in nodes { let s = node.span(); if s != Span::ZERO { return s; } }
    Span::ZERO
}

// ──── AST 节点枚举 ────

#[derive(Debug, Clone)]
pub enum ASTNode {
    Program(Vec<ASTNode>, Span),

    VariableDecl { name: String, is_mut: bool, var_type: Option<Type>, init: Option<Box<ASTNode>>, span: Span },
    FinalDecl    { name: String, var_type: Option<Type>, init: Box<ASTNode>, span: Span },

    FunctionDecl {
        name: String, params: Vec<Param>, template_params: Vec<TemplateParam>,
        return_type: Type, throw_types: Vec<Type>, contract: Option<FnContract>,
        body: Box<ASTNode>, span: Span,
    },

    StructDecl  { name: String, template_params: Vec<TemplateParam>, fields: Vec<StructField>, invariant: Option<Box<ASTNode>>, span: Span },
    EnumDecl    { name: String, template_params: Vec<TemplateParam>, fields: Vec<EnumField>, span: Span },
    UnionDecl   { name: String, template_params: Vec<TemplateParam>, fields: Vec<UnionField>, span: Span },
    TraitDecl   { name: String, body: Box<ASTNode>, span: Span },
    ModuleDecl  { name: String, body: Box<ASTNode>, span: Span },
    ImplDecl     { impl_type: Type, template_params: Vec<TemplateParam>, trait_name: Option<String>, body: Box<ASTNode>, span: Span },
    TypeAlias   { name: String, aliased_type: Type, span: Span },

    IncludeDecl { path: String, span: Span },
    DefineDecl  { name: String, value: String, span: Span },
    AliasDecl   { name: String, target: String, span: Span },

    Block(Vec<ASTNode>, Span),

    IfStmt   { condition: Box<ASTNode>, then_branch: Box<ASTNode>, else_branch: Option<Box<ASTNode>>, span: Span },
    LoopStmt { init: Option<Box<ASTNode>>, condition: Option<Box<ASTNode>>, update: Option<Box<ASTNode>>, body: Box<ASTNode>, span: Span },
    MatchStmt { scrutinee: Box<ASTNode>, arms: Vec<MatchArm>, span: Span },

    AssignExpr { target: String, value: Box<ASTNode>, span: Span },
    MoveExpr   { target: String, value: Box<ASTNode>, span: Span },
    BinaryExpr { op: String, left: Box<ASTNode>, right: Box<ASTNode>, span: Span },
    UnaryExpr  { op: String, operand: Box<ASTNode>, span: Span },
    CallExpr   { callee: Box<ASTNode>, args: Vec<ASTNode>, span: Span },
    FieldAccess { object: Box<ASTNode>, field: String, span: Span },

    Identifier(String, Span),
    IntegerLiteral(String, Span), DecimalLiteral(String, Span), StringLiteral(String, Span), CharLiteral(String, Span),

    ReturnStmt(Option<Box<ASTNode>>, Span),
    BreakStmt(Span), ContinueStmt(Span),
    DeferStmt(Box<ASTNode>, Span),
    ExprStmt(Box<ASTNode>, Span),

    Error(String, Span),
}

impl ASTNode {
    pub fn span(&self) -> Span {
        match self {
            ASTNode::Program(_, s) => *s,
            ASTNode::VariableDecl { span, .. } | ASTNode::FinalDecl { span, .. }
            | ASTNode::FunctionDecl { span, .. } | ASTNode::StructDecl { span, .. }
            | ASTNode::EnumDecl { span, .. } | ASTNode::UnionDecl { span, .. }
            | ASTNode::TraitDecl { span, .. } | ASTNode::ModuleDecl { span, .. }
            | ASTNode::ImplDecl { span, .. } | ASTNode::TypeAlias { span, .. }
            | ASTNode::IncludeDecl { span, .. } | ASTNode::DefineDecl { span, .. }
            | ASTNode::AliasDecl { span, .. } => *span,
            ASTNode::Block(_, s) | ASTNode::IfStmt { span: s, .. }
            | ASTNode::LoopStmt { span: s, .. } | ASTNode::MatchStmt { span: s, .. }
            | ASTNode::AssignExpr { span: s, .. } | ASTNode::MoveExpr { span: s, .. }
            | ASTNode::BinaryExpr { span: s, .. } | ASTNode::UnaryExpr { span: s, .. }
            | ASTNode::CallExpr { span: s, .. } | ASTNode::FieldAccess { span: s, .. } => *s,
            ASTNode::Identifier(_, s) | ASTNode::IntegerLiteral(_, s) | ASTNode::DecimalLiteral(_, s)
            | ASTNode::StringLiteral(_, s) | ASTNode::CharLiteral(_, s) => *s,
            ASTNode::ReturnStmt(_, s) | ASTNode::BreakStmt(s) | ASTNode::ContinueStmt(s)
            | ASTNode::DeferStmt(_, s) | ASTNode::ExprStmt(_, s) | ASTNode::Error(_, s) => *s,
        }
    }
}

// ──── Visitor 模式 ────

pub trait ASTVisitor<T> {
    fn visit_program(&mut self, decls: &[ASTNode], span: Span) -> T;
    fn visit_var_decl(&mut self, name: &str, is_mut: bool, var_type: &Option<Type>, init: &Option<Box<ASTNode>>, span: Span) -> T;
    fn visit_final_decl(&mut self, name: &str, var_type: &Option<Type>, init: &Box<ASTNode>, span: Span) -> T;
    fn visit_fn_decl(&mut self, name: &str, params: &[Param], template_params: &[TemplateParam], return_type: &Type, throw_types: &[Type], contract: &Option<FnContract>, body: &ASTNode, span: Span) -> T;
    fn visit_struct_decl(&mut self, name: &str, template_params: &[TemplateParam], fields: &[StructField], invariant: &Option<Box<ASTNode>>, span: Span) -> T;
    fn visit_enum_decl(&mut self, name: &str, template_params: &[TemplateParam], fields: &[EnumField], span: Span) -> T;
    fn visit_union_decl(&mut self, name: &str, template_params: &[TemplateParam], fields: &[UnionField], span: Span) -> T;
    fn visit_trait_decl(&mut self, name: &str, body: &ASTNode, span: Span) -> T;
    fn visit_module_decl(&mut self, name: &str, body: &ASTNode, span: Span) -> T;
    fn visit_impl_decl(&mut self, impl_type: &Type, template_params: &[TemplateParam], trait_name: &Option<String>, body: &ASTNode, span: Span) -> T;
    fn visit_type_alias(&mut self, name: &str, aliased_type: &Type, span: Span) -> T;
    fn visit_include_decl(&mut self, path: &str, span: Span) -> T;
    fn visit_define_decl(&mut self, name: &str, value: &str, span: Span) -> T;
    fn visit_alias_decl(&mut self, name: &str, target: &str, span: Span) -> T;
    fn visit_block(&mut self, stmts: &[ASTNode], span: Span) -> T;
    fn visit_if_stmt(&mut self, condition: &ASTNode, then_branch: &ASTNode, else_branch: &Option<Box<ASTNode>>, span: Span) -> T;
    fn visit_loop_stmt(&mut self, init: &Option<Box<ASTNode>>, condition: &Option<Box<ASTNode>>, update: &Option<Box<ASTNode>>, body: &ASTNode, span: Span) -> T;
    fn visit_match_stmt(&mut self, scrutinee: &ASTNode, arms: &[MatchArm], span: Span) -> T;
    fn visit_assign_expr(&mut self, target: &str, value: &ASTNode, span: Span) -> T;
    fn visit_move_expr(&mut self, target: &str, value: &ASTNode, span: Span) -> T;
    fn visit_binary_expr(&mut self, op: &str, left: &ASTNode, right: &ASTNode, span: Span) -> T;
    fn visit_unary_expr(&mut self, op: &str, operand: &ASTNode, span: Span) -> T;
    fn visit_call_expr(&mut self, callee: &ASTNode, args: &[ASTNode], span: Span) -> T;
    fn visit_field_access(&mut self, object: &ASTNode, field: &str, span: Span) -> T;
    fn visit_identifier(&mut self, name: &str, span: Span) -> T;
    fn visit_integer_literal(&mut self, value: &str, span: Span) -> T;
    fn visit_decimal_literal(&mut self, value: &str, span: Span) -> T;
    fn visit_string_literal(&mut self, value: &str, span: Span) -> T;
    fn visit_char_literal(&mut self, value: &str, span: Span) -> T;
    fn visit_return_stmt(&mut self, expr: &Option<Box<ASTNode>>, span: Span) -> T;
    fn visit_break_stmt(&mut self, span: Span) -> T;
    fn visit_continue_stmt(&mut self, span: Span) -> T;
    fn visit_defer_stmt(&mut self, expr: &ASTNode, span: Span) -> T;
    fn visit_expr_stmt(&mut self, expr: &ASTNode, span: Span) -> T;
    fn visit_error(&mut self, msg: &str, span: Span) -> T;
}

impl ASTNode {
    pub fn accept<T>(&self, v: &mut impl ASTVisitor<T>) -> T {
        match self {
            ASTNode::Program(decls, s) => v.visit_program(decls, *s),
            ASTNode::VariableDecl { name, is_mut, var_type, init, span } => v.visit_var_decl(name, *is_mut, var_type, init, *span),
            ASTNode::FinalDecl { name, var_type, init, span } => v.visit_final_decl(name, var_type, init, *span),
            ASTNode::FunctionDecl { name, params, template_params, return_type, throw_types, contract, body, span } => v.visit_fn_decl(name, params, template_params, return_type, throw_types, contract, body, *span),
            ASTNode::StructDecl { name, template_params, fields, invariant, span } => v.visit_struct_decl(name, template_params, fields, invariant, *span),
            ASTNode::EnumDecl { name, template_params, fields, span } => v.visit_enum_decl(name, template_params, fields, *span),
            ASTNode::UnionDecl { name, template_params, fields, span } => v.visit_union_decl(name, template_params, fields, *span),
            ASTNode::TraitDecl { name, body, span } => v.visit_trait_decl(name, body, *span),
            ASTNode::ModuleDecl { name, body, span } => v.visit_module_decl(name, body, *span),
            ASTNode::ImplDecl { impl_type, template_params, trait_name, body, span } => v.visit_impl_decl(impl_type, template_params, trait_name, body, *span),
            ASTNode::TypeAlias { name, aliased_type, span } => v.visit_type_alias(name, aliased_type, *span),
            ASTNode::IncludeDecl { path, span } => v.visit_include_decl(path, *span),
            ASTNode::DefineDecl { name, value, span } => v.visit_define_decl(name, value, *span),
            ASTNode::AliasDecl { name, target, span } => v.visit_alias_decl(name, target, *span),
            ASTNode::Block(stmts, s) => v.visit_block(stmts, *s),
            ASTNode::IfStmt { condition, then_branch, else_branch, span } => v.visit_if_stmt(condition, then_branch, else_branch, *span),
            ASTNode::LoopStmt { init, condition, update, body, span } => v.visit_loop_stmt(init, condition, update, body, *span),
            ASTNode::MatchStmt { scrutinee, arms, span } => v.visit_match_stmt(scrutinee, arms, *span),
            ASTNode::AssignExpr { target, value, span } => v.visit_assign_expr(target, value, *span),
            ASTNode::MoveExpr { target, value, span } => v.visit_move_expr(target, value, *span),
            ASTNode::BinaryExpr { op, left, right, span } => v.visit_binary_expr(op, left, right, *span),
            ASTNode::UnaryExpr { op, operand, span } => v.visit_unary_expr(op, operand, *span),
            ASTNode::CallExpr { callee, args, span } => v.visit_call_expr(callee, args, *span),
            ASTNode::FieldAccess { object, field, span } => v.visit_field_access(object, field, *span),
            ASTNode::Identifier(name, s) => v.visit_identifier(name, *s),
            ASTNode::IntegerLiteral(val, s) => v.visit_integer_literal(val, *s),
            ASTNode::DecimalLiteral(val, s) => v.visit_decimal_literal(val, *s),
            ASTNode::StringLiteral(val, s) => v.visit_string_literal(val, *s),
            ASTNode::CharLiteral(val, s) => v.visit_char_literal(val, *s),
            ASTNode::ReturnStmt(expr, s) => v.visit_return_stmt(expr, *s),
            ASTNode::BreakStmt(s) => v.visit_break_stmt(*s),
            ASTNode::ContinueStmt(s) => v.visit_continue_stmt(*s),
            ASTNode::DeferStmt(expr, s) => v.visit_defer_stmt(expr, *s),
            ASTNode::ExprStmt(expr, s) => v.visit_expr_stmt(expr, *s),
            ASTNode::Error(msg, s) => v.visit_error(msg, *s),
        }
    }
}

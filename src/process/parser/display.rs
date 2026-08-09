// ──── AST 树形显示 ────

use super::ast::*;

impl ASTNode {
    /// 以树形格式输出 AST（模仿项目文件结构风格）
    pub fn to_tree_string(&self) -> String {
        let mut lines = vec![self.label()];
        self.render_children(&mut lines, "");
        lines.join("\n")
    }

    /// 当前节点的标签
    fn label(&self) -> String {
        match self {
            ASTNode::Program(_, _) => "Program".to_string(),
            ASTNode::VariableDecl { name, is_mut, .. } => {
                if *is_mut {
                    format!("VariableDecl(\"{}\", mut)", name)
                } else {
                    format!("VariableDecl(\"{}\")", name)
                }
            }
            ASTNode::FinalDecl { name, .. } => format!("FinalDecl(\"{}\")", name),
            ASTNode::FunctionDecl { name, .. } => format!("FunctionDecl(\"{}\")", name),
            ASTNode::StructDecl { name, .. } => format!("StructDecl(\"{}\")", name),
            ASTNode::TraitDecl { name, .. } => format!("TraitDecl(\"{}\")", name),
            ASTNode::ModuleDecl { name, .. } => format!("ModuleDecl(\"{}\")", name),
            ASTNode::ImplDecl { impl_type, trait_name, .. } => {
                if let Some(t) = trait_name {
                    format!("ImplDecl(\"{}\", trait=\"{}\")", impl_type.name, t)
                } else {
                    format!("ImplDecl(\"{}\")", impl_type.name)
                }
            }
            ASTNode::TypeAlias { name, .. } => format!("TypeAlias(\"{}\")", name),
            ASTNode::EnumDecl { name, .. } => format!("EnumDecl(\"{}\")", name),
            ASTNode::UnionDecl { name, .. } => format!("UnionDecl(\"{}\")", name),
            ASTNode::IncludeDecl { path, .. } => format!("IncludeDecl(\"{}\")", path),
            ASTNode::DefineDecl { name, .. } => format!("DefineDecl(\"{}\")", name),
            ASTNode::AliasDecl { name, target, .. } => format!("AliasDecl(\"{}\" = \"{}\")", name, target),
            ASTNode::Block(_, _) => "Block".to_string(),
            ASTNode::IfStmt { .. } => "IfStmt".to_string(),
            ASTNode::LoopStmt { .. } => "LoopStmt".to_string(),
            ASTNode::MatchStmt { .. } => "MatchStmt".to_string(),
            ASTNode::AssignExpr { target, .. } => format!("Assign(\"{}\")", target),
            ASTNode::MoveExpr { target, .. } => format!("Move(\"{}\")", target),
            ASTNode::BinaryExpr { op, .. } => format!("BinaryExpr(\"{}\")", op),
            ASTNode::UnaryExpr { op, .. } => format!("UnaryExpr(\"{}\")", op),
            ASTNode::CallExpr { .. } => "Call".to_string(),
            ASTNode::FieldAccess { field, .. } => format!("FieldAccess(\".{}\")", field),
            ASTNode::Identifier(name, _) => format!("Identifier(\"{}\")", name),
            ASTNode::IntegerLiteral(v, _) => format!("IntegerLiteral({})", v),
            ASTNode::DecimalLiteral(v, _) => format!("DecimalLiteral({})", v),
            ASTNode::StringLiteral(v, _) => format!("StringLiteral(\"{}\")", v),
            ASTNode::CharLiteral(v, _) => format!("CharLiteral('{}')", v),
            ASTNode::ReturnStmt(_, _) => "ReturnStmt".to_string(),
            ASTNode::BreakStmt(_) => "BreakStmt".to_string(),
            ASTNode::ContinueStmt(_) => "ContinueStmt".to_string(),
            ASTNode::DeferStmt(_, _) => "DeferStmt".to_string(),
            ASTNode::ExprStmt(_, _) => "ExprStmt".to_string(),
            ASTNode::Error(msg, _) => format!("Error(\"{}\")", msg),
        }
    }

    /// 渲染当前节点的所有子节点（递归）
    fn render_children(&self, lines: &mut Vec<String>, prefix: &str) {
        match self {
            ASTNode::Program(decls, _) => {
                render_ast_list(decls, lines, prefix);
            }
            ASTNode::VariableDecl { var_type, init, .. } => {
                if let Some(ty) = var_type {
                    render_type_item(ty, "type", lines, prefix);
                }
                if let Some(expr) = init {
                    render_single_child("init", expr, lines, prefix);
                }
            }
            ASTNode::FinalDecl { var_type, init, .. } => {
                if let Some(ty) = var_type {
                    render_type_item(ty, "type", lines, prefix);
                }
                render_single_child("init", init, lines, prefix);
            }
            ASTNode::FunctionDecl {
                params,
                return_type,
                body,
                ..
            } => {
                // 参数列表
                if !params.is_empty() {
                    let param_prefix = format!("{}|   ", prefix);
                    let n = params.len();
                    for (i, p) in params.iter().enumerate() {
                        let is_last = i == n - 1;
                        let label = format!("Param(\"{}\")", p.name);
                        lines.push(format!("{}|-- {}", prefix, label));
                        // 参数的类型
                        let type_label = format!("type: Type(\"{}\")", p.param_type.name);
                        lines.push(format!("{}|-- {}", param_prefix, type_label));
                        if !is_last {
                            lines.push(format!("{}|", param_prefix));
                        }
                    }
                }
                // 返回类型
                lines.push(format!(
                    "{}|-- return: Type(\"{}\")",
                    prefix, return_type.name
                ));
                // 函数体
                let body_prefix = format!("{}|   ", prefix);
                lines.push(format!("{}|-- body: {}", prefix, body.label()));
                body.render_children(lines, &body_prefix);
            }
            ASTNode::StructDecl { fields, invariant, .. } => {
                if !fields.is_empty() {
                    let n = fields.len();
                    let has_inv = invariant.is_some();
                    for (i, f) in fields.iter().enumerate() {
                        let is_last = i == n - 1 && !has_inv;
                        let label = if f.is_pub {
                            format!("Field(\"{}\", pub): Type(\"{}\")", f.name, f.field_type.name)
                        } else {
                            format!("Field(\"{}\"): Type(\"{}\")", f.name, f.field_type.name)
                        };
                        lines.push(format!("{}|-- {}", prefix, label));
                        if !is_last {
                            lines.push(format!("{}|", prefix));
                        }
                    }
                }
                if let Some(inv) = invariant {
                    render_single_child("invariant", inv, lines, prefix);
                }
            }
            ASTNode::TraitDecl { body, .. } => {
                render_single_child("body", body, lines, prefix);
            }
            ASTNode::ModuleDecl { body, .. } => {
                render_single_child("body", body, lines, prefix);
            }
            ASTNode::ImplDecl { body, .. } => {
                render_single_child("body", body, lines, prefix);
            }
            ASTNode::TypeAlias { aliased_type, .. } => {
                lines.push(format!(
                    "{}|-- aliased: Type(\"{}\")",
                    prefix, aliased_type.name
                ));
            }
            ASTNode::EnumDecl { fields, .. } => {
                if !fields.is_empty() {
                    let n = fields.len();
                    for (i, f) in fields.iter().enumerate() {
                        let is_last = i == n - 1;
                        let label = if let Some(payload) = &f.payload {
                            format!("EnumField(\"{}\", payload: Type(\"{}\"))", f.name, payload.name)
                        } else {
                            format!("EnumField(\"{}\")", f.name)
                        };
                        lines.push(format!("{}|-- {}", prefix, label));
                        if !is_last {
                            lines.push(format!("{}|", prefix));
                        }
                    }
                }
            }
            ASTNode::UnionDecl { fields, .. } => {
                if !fields.is_empty() {
                    let n = fields.len();
                    for (i, f) in fields.iter().enumerate() {
                        let is_last = i == n - 1;
                        let label = if f.is_pub {
                            format!("UnionField(\"{}\", pub): Type(\"{}\")", f.name, f.field_type.name)
                        } else {
                            format!("UnionField(\"{}\"): Type(\"{}\")", f.name, f.field_type.name)
                        };
                        lines.push(format!("{}|-- {}", prefix, label));
                        if !is_last {
                            lines.push(format!("{}|", prefix));
                        }
                    }
                }
            }
            ASTNode::IncludeDecl { .. } => {}
            ASTNode::DefineDecl { .. } => {}
            ASTNode::AliasDecl { .. } => {}
            ASTNode::Block(stmts, _) => {
                render_ast_list(stmts, lines, prefix);
            }
            ASTNode::IfStmt {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let mut kids: Vec<(&str, &ASTNode)> =
                    vec![("condition", condition), ("then", then_branch)];
                if let Some(else_b) = else_branch {
                    kids.push(("else", else_b));
                }
                render_kids_ref(&kids, lines, prefix);
            }
            ASTNode::LoopStmt { init, condition, update, body, .. } => {
                if let Some(init_e) = init {
                    render_single_child("init", init_e, lines, prefix);
                }
                if let Some(cond) = condition {
                    render_single_child("condition", cond, lines, prefix);
                }
                if let Some(upd) = update {
                    render_single_child("update", upd, lines, prefix);
                }
                render_single_child("body", body, lines, prefix);
            }
            ASTNode::MatchStmt { scrutinee, arms, .. } => {
                render_single_child("scrutinee", scrutinee, lines, prefix);
                let arm_prefix = format!("{}|   ", prefix);
                for (i, arm) in arms.iter().enumerate() {
                    let is_last = i == arms.len() - 1;
                    lines.push(format!("{}|-- pattern: {}", prefix, arm.pattern.label()));
                    arm.pattern.render_children(lines, &arm_prefix);
                    if has_visible_children(&arm.pattern) && !is_last {
                        lines.push(format!("{}|", prefix));
                    }
                    lines.push(format!("{}|-- body: {}", prefix, arm.body.label()));
                    arm.body.render_children(lines, &arm_prefix);
                    if !is_last && has_visible_children(&arm.body) {
                        lines.push(format!("{}|", prefix));
                    }
                }
            }
            ASTNode::AssignExpr { value, .. } => {
                render_single_child("value", value, lines, prefix);
            }
            ASTNode::MoveExpr { value, .. } => {
                render_single_child("value", value, lines, prefix);
            }
            ASTNode::BinaryExpr { left, right, .. } => {
                let kids: Vec<(&str, &ASTNode)> = vec![("left", left), ("right", right)];
                render_kids_ref(&kids, lines, prefix);
            }
            ASTNode::UnaryExpr { operand, .. } => {
                render_single_child("operand", operand, lines, prefix);
            }
            ASTNode::CallExpr { callee, args, .. } => {
                // 预先分配所有 label 字符串，避免 Box::leak
                let mut label_strings: Vec<String> = vec!["callee".to_string()];
                for i in 0..args.len() {
                    label_strings.push(format!("arg[{}]", i));
                }
                let mut kids: Vec<(&str, &ASTNode)> = vec![("callee", callee)];
                for (i, arg) in args.iter().enumerate() {
                    kids.push((&label_strings[i + 1], arg));
                }
                render_kids_ref(&kids, lines, prefix);
            }
            ASTNode::FieldAccess { object, .. } => {
                render_single_child("object", object, lines, prefix);
            }
            ASTNode::ReturnStmt(expr, _) => {
                if let Some(e) = expr {
                    render_single_child("value", e, lines, prefix);
                }
            }
            ASTNode::DeferStmt(expr, _) => {
                render_single_child("expr", expr, lines, prefix);
            }
            ASTNode::ExprStmt(expr, _) => {
                render_single_child("expr", expr, lines, prefix);
            }
            // 叶子节点：无子节点
            ASTNode::Identifier(_, _)
            | ASTNode::IntegerLiteral(_, _)
            | ASTNode::DecimalLiteral(_, _)
            | ASTNode::StringLiteral(_, _)
            | ASTNode::CharLiteral(_, _)
            | ASTNode::BreakStmt(_)
            | ASTNode::ContinueStmt(_)
            | ASTNode::Error(_, _) => {}
        }
    }
}

/// 渲染 Type 条目（Type 不是 ASTNode，需要特殊处理）
fn render_type_item(ty: &Type, label: &str, lines: &mut Vec<String>, prefix: &str) {
    lines.push(format!("{}|-- {}: Type(\"{}\")", prefix, label, ty.name));
}

/// 渲染单个子 ASTNode
fn render_single_child(label: &str, child: &ASTNode, lines: &mut Vec<String>, prefix: &str) {
    let child_prefix = format!("{}|   ", prefix);
    lines.push(format!("{}|-- {}: {}", prefix, label, child.label()));
    child.render_children(lines, &child_prefix);
}

/// 渲染一组 &ASTNode（核心渲染函数）
fn render_kids_ref(kids: &[(&str, &ASTNode)], lines: &mut Vec<String>, prefix: &str) {
    let n = kids.len();
    let child_prefix = format!("{}|   ", prefix);
    for (i, (label, child)) in kids.iter().enumerate() {
        let is_last = i == n - 1;
        let line_label = format!("{}: {}", label, child.label());
        lines.push(format!("{}|-- {}", prefix, line_label));
        child.render_children(lines, &child_prefix);
        // 非末子节点且有子节点时，插入分隔竖线
        if !is_last && has_visible_children(child) {
            lines.push(format!("{}|", prefix));
        }
    }
}

/// 渲染 ASTNode 列表
fn render_ast_list(nodes: &[ASTNode], lines: &mut Vec<String>, prefix: &str) {
    let n = nodes.len();
    let child_prefix = format!("{}|   ", prefix);
    for (i, node) in nodes.iter().enumerate() {
        let is_last = i == n - 1;
        lines.push(format!("{}|-- {}", prefix, node.label()));
        node.render_children(lines, &child_prefix);
        if !is_last && has_visible_children(node) {
            lines.push(format!("{}|", prefix));
        }
    }
}

/// 判断节点是否有可见子节点（叶子节点返回 false）
fn has_visible_children(node: &ASTNode) -> bool {
    match node {
        ASTNode::Program(v, _) => !v.is_empty(),
        ASTNode::VariableDecl { var_type, init, .. } => var_type.is_some() || init.is_some(),
        ASTNode::FinalDecl { var_type, .. } => var_type.is_some(),
        ASTNode::FunctionDecl { params, .. } => !params.is_empty(),
        ASTNode::StructDecl { fields, invariant, .. } => !fields.is_empty() || invariant.is_some(),
        ASTNode::TraitDecl { .. } => true,
        ASTNode::ModuleDecl { .. } => true,
        ASTNode::ImplDecl { .. } => true,
        ASTNode::TypeAlias { .. } => true,
        ASTNode::EnumDecl { fields, .. } => !fields.is_empty(),
        ASTNode::UnionDecl { fields, .. } => !fields.is_empty(),
        ASTNode::IncludeDecl { .. } => false,
        ASTNode::DefineDecl { .. } => false,
        ASTNode::AliasDecl { .. } => false,
        ASTNode::Block(v, _) => !v.is_empty(),
        ASTNode::IfStmt { .. } => true,
        ASTNode::LoopStmt { .. } => true,
        ASTNode::MatchStmt { .. } => true,
        ASTNode::AssignExpr { .. } => true,
        ASTNode::MoveExpr { .. } => true,
        ASTNode::BinaryExpr { .. } => true,
        ASTNode::UnaryExpr { .. } => true,
        ASTNode::CallExpr { callee: _, args, .. } => !args.is_empty(),
        ASTNode::FieldAccess { .. } => true,
        ASTNode::ReturnStmt(opt, _) => opt.is_some(),
        ASTNode::DeferStmt(_, _) => true,
        ASTNode::ExprStmt(_, _) => true,
        ASTNode::Identifier(_, _)
        | ASTNode::IntegerLiteral(_, _)
        | ASTNode::DecimalLiteral(_, _)
        | ASTNode::StringLiteral(_, _)
        | ASTNode::CharLiteral(_, _)
        | ASTNode::BreakStmt(_)
        | ASTNode::ContinueStmt(_)
        | ASTNode::Error(_, _) => false,
    }
}

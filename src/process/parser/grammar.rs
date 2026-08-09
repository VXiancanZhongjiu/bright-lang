//! Bright 语言语法定义 — 按 bright.ebnf 组织，集中管理所有产生式、运算符优先级、AST 构建映射
//!
//! ## 使用方式
//!
//! 调校语法只需修改本文件，引擎（earley.rs）逻辑零改动：
//! 1. 增删产生式 → 修改对应的 add_*_rules 子函数
//! 2. 调整优先级 → 修改 `add_expression_rules()` 中的表达式层级规则
//! 3. 修改 AST 构建 → 修改各条 `rule_with_builder` 的回调
//!
//! ## 运算符优先级体系（由低到高，对应 EBNF Expression / Expression13..Expression1）
//!
//! ```text
//! 层级      运算符                                  结合性   EBNF 规则
//! ─────────────────────────────────────────────────────────────────
//!  L1        =  <-  (赋值/移动)                      右→左    Expression
//!  L2        ||                                     左→左    Expression13
//!  L3        &&                                     左→左    Expression12
//!  L4        ==  !=                                 左→左    Expression11
//!  L5        <  >  <=  >=                           左→左    Expression10
//!  L6        |  ^  (按位或/异或)                     左→左    Expression9
//!  L7        &  (按位与)                             左→左    Expression8
//!  L8        <<  >>                                 左→左    Expression7
//!  L9        +  -                                   左→左    Expression6
//! L10        *  /  //  %  %%                        左→左    Expression5
//! L11        **  (幂)                               右→左    Expression4
//! L12        一元前缀: - ! ~ ++ -- & ^               —        Expression3
//! L13        后缀调用: () [] . :: ; 后缀: ^ ++ --     —        Expression2
//! Atom       —                                      —        Expression1
//! ```
//!
//! 注：
//! - `^` 前缀(引用声明)/后缀(解引用)优先级相同，均高于中缀(按位异或)
//! - `&` 前缀(取引用)与中缀(按位与)同级，由上下文自动区分
//! - Earley 解析器天然支持左递归，无需文法层面消除。

use super::ast::*;
use super::earley::*;
use crate::process::lexer::token::TokenType;

/// 构建完整的 Bright 语言文法（按 bright.ebnf 组织）
///
/// 起始符为 `Program`，对应 `<Program> = <TopLevelItem>*`。
/// 表达式按优先级分层，每层一个非终结符，通过左递归实现左结合。
/// 各章节拆分至独立子函数，调校时按需定位修改。
pub fn make_bright_grammar() -> Grammar {
    let mut g = Grammar::new("Program");
    add_program_rules(&mut g);
    add_preprocessor_rules(&mut g);
    add_var_decl_rules(&mut g);
    add_fn_decl_rules(&mut g);
    add_type_decl_rules(&mut g);
    add_stmt_rules(&mut g);
    add_block_rules(&mut g);
    add_expression_rules(&mut g);
    g
}

// ══════════════════════════════════════════════════════════════════════════════
// <Program> / <TopLevelItem>
// ══════════════════════════════════════════════════════════════════════════════

/// <Program> = <TopLevelItem>*  (隐式 EOF)
fn add_program_rules(g: &mut Grammar) {
    // <Program> = <TopLevelItem>*
    let items = g.star(vec![nt("TopLevelItem")]);
    g.rule_with_builder(
        "Program",
        "Program",
        vec![items, eof()],
        |c| match &c[0] {
            ASTNode::Block(decls, _) => ASTNode::Program(decls.clone(), span_of(c)),
            _ => ASTNode::Program(Vec::new(), span_of(c)),
        },
    );

    // <TopLevelItem> 透传规则
    g.rule("Top->VarDecl", "TopLevelItem", vec![nt("VariableDeclaration")]);
    g.rule("Top->ConstDecl", "TopLevelItem", vec![nt("ConstantDeclaration")]);
    g.rule("Top->FnDecl", "TopLevelItem", vec![nt("FunctionDeclaration")]);
    g.rule("Top->StructDecl", "TopLevelItem", vec![nt("StructDeclaration")]);
    g.rule("Top->EnumDecl", "TopLevelItem", vec![nt("EnumDeclaration")]);
    g.rule("Top->UnionDecl", "TopLevelItem", vec![nt("UnionDeclaration")]);
    g.rule("Top->TraitDecl", "TopLevelItem", vec![nt("TraitDeclaration")]);
    g.rule("Top->ModuleDecl", "TopLevelItem", vec![nt("ModuleDeclaration")]);
    g.rule("Top->ModuleAliasDecl", "TopLevelItem", vec![nt("ModuleAliasDeclaration")]);
    g.rule("Top->ImplDecl", "TopLevelItem", vec![nt("ImplementDeclaration")]);
    g.rule("Top->TraitImplDecl", "TopLevelItem", vec![nt("TraitImplementDeclaration")]);
    g.rule("Top->TypeAlias", "TopLevelItem", vec![nt("TypeAliasDeclaration")]);
    g.rule("Top->IdAlias", "TopLevelItem", vec![nt("IdentifierAliasDeclaration")]);
    g.rule("Top->Include", "TopLevelItem", vec![nt("IncludeDeclaration")]);
    g.rule("Top->Define", "TopLevelItem", vec![nt("DefineDeclaration")]);
    g.rule("Top->Stmt", "TopLevelItem", vec![nt("Statement")]);

    // <ExpressionStatement> = <Expression>, ";"
    // 作为 TopLevelItem 的场景
    g.rule_with_builder(
        "ExprStmt",
        "TopLevelItem",
        vec![nt("Expression"), sym(";")],
        |c| ASTNode::ExprStmt(Box::new(c[0].clone()), span_of(c)),
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 预处理指令
// ══════════════════════════════════════════════════════════════════════════════

/// <IncludeDeclaration> = #include, <StringLiteral>, ";"
/// <DefineDeclaration>  = #define,  <Identifier>, "=", "`", <Identifier>, "`", ";"
fn add_preprocessor_rules(g: &mut Grammar) {
    // <IncludeDeclaration>
    g.rule_with_builder(
        "IncludeDecl",
        "IncludeDeclaration",
        vec![
            Sym::Exact { ty: TokenType::MacroInstruction, lexeme: "include" },
            str_lit(),
            sym(";"),
        ],
        |c| {
            let path = id_from_node(&c[1]);
            ASTNode::IncludeDecl { path, span: span_of(c) }
        },
    );

    // <DefineDeclaration>
    g.rule_with_builder(
        "DefineDecl",
        "DefineDeclaration",
        vec![
            Sym::Exact { ty: TokenType::MacroInstruction, lexeme: "define" },
            id(),
            sym("="),
            sym("`"),
            id(),
            sym("`"),
            sym(";"),
        ],
        |c| ASTNode::DefineDecl {
            name: id_from_node(&c[1]),
            value: id_from_node(&c[4]),
            span: span_of(c),
        },
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 变量 / 常量声明
// ══════════════════════════════════════════════════════════════════════════════

/// <VariableDeclaration> = "$var", ("$mut")?, <Identifier>, (":", <Type>)?, ("=" | "<-", <Expression>)?, ";"?
/// <ConstantDeclaration>  = "$const", <Identifier>, (":", <Type>)?, ("=" | "<-", <Expression>), ";"?
/// <Type> = "$mut"?, <Identifier>, <TemplateArguments>?
fn add_var_decl_rules(g: &mut Grammar) {
    // ── <VariableDeclaration> ──
    let opt_mut = g.opt(vec![kw("$mut")]);
    let opt_type_ann = g.opt(vec![sym(":"), nt("Type")]);
    let assign_op = g.choice(&[vec![sym("=")], vec![sym("<-")]]);
    let opt_init = g.opt(vec![assign_op, nt("Expression")]);
    let opt_semi = g.opt(vec![sym(";")]);
    g.rule_with_builder(
        "VarDecl",
        "VariableDeclaration",
        vec![kw("$var"), opt_mut, id(), opt_type_ann, opt_init, opt_semi],
        |c| ASTNode::VariableDecl {
            name: id_from_node(&c[2]),
            is_mut: opt_matched(&c[1]),
            var_type: opt_at(&c[3], 1).map(type_from_node),
            init: opt_at(&c[4], 1).map(|e| Box::new(e.clone())),
            span: span_of(c),
        },
    );

    // ── <ConstantDeclaration> ──
    let assign_op2 = g.choice(&[vec![sym("=")], vec![sym("<-")]]);
    let opt_type_ann2 = g.opt(vec![sym(":"), nt("Type")]);
    let opt_semi2 = g.opt(vec![sym(";")]);
    g.rule_with_builder(
        "ConstDecl",
        "ConstantDeclaration",
        vec![kw("$const"), id(), opt_type_ann2, assign_op2, nt("Expression"), opt_semi2],
        |c| ASTNode::FinalDecl {
            name: id_from_node(&c[1]),
            var_type: opt_at(&c[2], 1).map(type_from_node),
            init: Box::new(c[4].clone()),
            span: span_of(c),
        },
    );

    // ── <Type> ──
    let opt_mut_prefix = g.opt(vec![kw("$mut")]);
    let opt_targs = g.opt(vec![nt("TemplateArguments")]);
    g.rule_with_builder(
        "Type=id",
        "Type",
        vec![opt_mut_prefix, id(), opt_targs],
        |c| ASTNode::Identifier(id_from_node(&c[1]), span_of(c)),
    );

    // ── <TemplateArguments> = "<", <TemplateArgument>, (",", <TemplateArgument>)*, ">" ──
    g.rule_with_builder(
        "TArgs1",
        "TemplateArguments",
        vec![sym("<"), nt("Type"), sym(">")],
        |c| ASTNode::Block(vec![c[1].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "TArgs+",
        "TemplateArguments",
        vec![nt("TemplateArguments"), sym(","), nt("Type")],
        |c| append_to_block(
            &items_of(&c[0]),
            &c[2],
            span_of(c),
        ),
    );
    // TemplateArguments 包裹在 < > 中间的多参数形式
    // 注：实际产生式靠左递归自动处理，TemplateArguments 已在 pkt() 外有 <…>
}

// ══════════════════════════════════════════════════════════════════════════════
// 函数声明
// ══════════════════════════════════════════════════════════════════════════════

/// <FunctionDeclaration> = "$fn", <Identifier>, <TemplateParameters>?, <FunctionParameters>,
///     "->", <Type>, ("|", "$throw", <ThrowList> | "_")?, <FunctionContract>?, <CodeBlock>, ";"?
/// <FunctionParameters>  = "(", (<FunctionParameter>, (",", <FunctionParameter>)*)?, ")"
/// <FunctionParameter>   = <Identifier>, ":", <Type>
/// <TemplateParameters>  = "<", <TemplateParameter>, (",", <TemplateParameter>)*, ">"
/// <TemplateParameter>   = "$type", ("..."?, <Identifier>)
/// <ThrowList>           = <Type>, (",", <Type>)*
/// <FunctionContract>    = "[[", "$require", <Expression>, ";", "$ensure", <Expression>, ";", "]]"
fn add_fn_decl_rules(g: &mut Grammar) {
    // ── <FunctionParameter> ──
    g.rule_with_builder(
        "FnParam",
        "FunctionParameter",
        vec![id(), sym(":"), nt("Type")],
        |c| ASTNode::Identifier(
            format!("{}:{}", id_from_node(&c[0]), id_from_node(&c[2])),
            span_of(c),
        ),
    );

    // ── <FunctionParameters> ──
    let opt_fparams = g.opt(vec![nt("FunctionParametersList")]);
    g.rule_with_builder(
        "FnParams",
        "FunctionParameters",
        vec![sym("("), opt_fparams, sym(")")],
        |c| match &c[1] {
            ASTNode::Block(params, _) => ASTNode::Block(params.clone(), span_of(c)),
            _ => ASTNode::Block(Vec::new(), span_of(c)),
        },
    );
    g.rule_with_builder(
        "FnParams1",
        "FunctionParametersList",
        vec![nt("FunctionParameter")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "FnParams+",
        "FunctionParametersList",
        vec![nt("FunctionParametersList"), sym(","), nt("FunctionParameter")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // ── <TemplateParameter> = "$type", ("..."?, <Identifier>) ──
    g.rule_with_builder(
        "TParam",
        "TemplateParameter",
        vec![kw("$type"), id()],
        |c| ASTNode::Identifier(id_from_node(&c[1]), span_of(c)),
    );

    // ── <TemplateParameters> ──
    let tparams_list = g.opt(vec![nt("TemplateParametersList")]);
    g.rule_with_builder(
        "TParams",
        "TemplateParameters",
        vec![sym("<"), tparams_list, sym(">")],
        |c| match &c[1] {
            ASTNode::Block(items, _) => ASTNode::Block(items.clone(), span_of(c)),
            _ => ASTNode::Block(Vec::new(), span_of(c)),
        },
    );
    g.rule_with_builder(
        "TParams1",
        "TemplateParametersList",
        vec![nt("TemplateParameter")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "TParams+",
        "TemplateParametersList",
        vec![nt("TemplateParametersList"), sym(","), nt("TemplateParameter")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // ── <ThrowList> ──
    g.rule_with_builder(
        "Throw1",
        "ThrowList",
        vec![nt("Type")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "Throw+",
        "ThrowList",
        vec![nt("ThrowList"), sym(","), nt("Type")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // ── <FunctionContract> ──
    g.rule_with_builder(
        "FnContract",
        "FunctionContract",
        vec![
            sym("[["),
            kw("$require"),
            nt("Expression"),
            sym(";"),
            kw("$ensure"),
            nt("Expression"),
            sym(";"),
            sym("]]"),
        ],
        |c| ASTNode::Block(
            vec![c[2].clone(), c[5].clone()],
            span_of(c),
        ),
    );

    // ── <FunctionDeclaration> ──
    let opt_tparams = g.opt(vec![nt("TemplateParameters")]);
    let opt_throw = g.opt(vec![sym("|"), kw("$throw"), nt("ThrowList")]);
    let opt_contract = g.opt(vec![nt("FunctionContract")]);
    let opt_semi = g.opt(vec![sym(";")]);
    g.rule_with_builder(
        "FnDecl",
        "FunctionDeclaration",
        vec![
            kw("$fn"),
            id(),
            opt_tparams,
            nt("FunctionParameters"),
            sym("->"),
            nt("Type"),
            opt_throw,
            opt_contract,
            nt("CodeBlock"),
            opt_semi,
        ],
        |c| ASTNode::FunctionDecl {
            name: id_from_node(&c[1]),
            params: params_from_node(&c[3]),
            template_params: extract_template_params(&c[2]),
            return_type: type_from_node(&c[5]),
            throw_types: extract_throw_types(&c[6]),
            contract: extract_contract(&c[7]),
            body: Box::new(c[8].clone()),
            span: span_of(c),
        },
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 类型声明 — 结构体 / 枚举 / 联合体 / 特质 / impl / 别名 / 模块
// ══════════════════════════════════════════════════════════════════════════════

/// <StructDeclaration> = "$type", <Identifier>, <TemplateParameters>?, "=", "$struct", <StructCodeBlock>, <StructContract>?, ";"?
/// <StructCodeBlock>   = "{", (<StructField>, (",", <StructField>)*)?, ",", "}"
/// <EnumDeclaration>   = "$type", <Identifier>, <TemplateParameters>?, "=", "$enum", <EnumCodeBlock>, ";"?
/// <UnionDeclaration>  = "$type", <Identifier>, <TemplateParameters>?, "=", "$union", <UnionCodeBlock>, ";"?
/// <TraitDeclaration>  = "$trait", <Identifier>, <CodeBlock>, ";"?
/// <ImplementDeclaration>          = "$impl", <TemplateParameters>?, <Type>, <CodeBlock>
/// <TraitImplementDeclaration>     = "$impl", <TemplateParameters>?, <Type>, ":", <Trait>, <CodeBlock>
/// <TypeAliasDeclaration>          = "$type", <Identifier>, "=", <Type>
/// <IdentifierAliasDeclaration>    = #define, <Identifier>, "=", <Identifier>
/// <ModuleDeclaration>             = "$module", <Identifier>, <CodeBlock>, ";"?
/// <ModuleAliasDeclaration>        = "$module", <Identifier>, "=", <Identifier>
fn add_type_decl_rules(g: &mut Grammar) {
    // ── <StructDeclaration> ──
    let opt_tparams = g.opt(vec![nt("TemplateParameters")]);
    let opt_contract = g.opt(vec![nt("StructContract")]);
    let opt_semi = g.opt(vec![sym(";")]);
    g.rule_with_builder(
        "StructDecl",
        "StructDeclaration",
        vec![
            kw("$type"),
            id(),
            opt_tparams.clone(),
            sym("="),
            kw("$struct"),
            nt("StructCodeBlock"),
            opt_contract,
            opt_semi.clone(),
        ],
        |c| ASTNode::StructDecl {
            name: id_from_node(&c[1]),
            template_params: extract_template_params(&c[2]),
            fields: extract_struct_fields(&c[5]),
            invariant: extract_invariant(&c[6]),
            span: span_of(c),
        },
    );

    // <StructCodeBlock> = "{", (<StructField>, (",", <StructField>)*)?, ",", "}"
    let sfields_opt = g.opt(vec![nt("StructFields")]);
    g.rule_with_builder(
        "StructBody",
        "StructCodeBlock",
        vec![sym("{"), sfields_opt, sym(","), sym("}")],
        |c| match &c[1] {
            ASTNode::Block(fields, _) => ASTNode::Block(fields.clone(), span_of(c)),
            _ => ASTNode::Block(Vec::new(), span_of(c)),
        },
    );
    g.rule_with_builder(
        "StructFields1",
        "StructFields",
        vec![nt("StructField")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "StructFields+",
        "StructFields",
        vec![nt("StructFields"), sym(","), nt("StructField")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // <StructField> = ("$pub")?, <Identifier>, ":", <Type>
    let opt_pub = g.opt(vec![kw("$pub")]);
    g.rule_with_builder(
        "StructField",
        "StructField",
        vec![opt_pub, id(), sym(":"), nt("Type")],
        |c| ASTNode::Identifier(
            format!("{}:{}", id_from_node(&c[1]), id_from_node(&c[3])),
            span_of(c),
        ),
    );

    // <StructContract> = "[[", "$invariant", <Expression>, ";", "]]"
    g.rule_with_builder(
        "StructContract",
        "StructContract",
        vec![sym("[["), kw("$invariant"), nt("Expression"), sym(";"), sym("]]")],
        |c| c[2].clone(),
    );

    // ── <EnumDeclaration> ──
    g.rule_with_builder(
        "EnumDecl",
        "EnumDeclaration",
        vec![
            kw("$type"),
            id(),
            opt_tparams.clone(),
            sym("="),
            kw("$enum"),
            nt("EnumCodeBlock"),
            opt_semi.clone(),
        ],
        |c| ASTNode::EnumDecl {
            name: id_from_node(&c[1]),
            template_params: extract_template_params(&c[2]),
            fields: extract_enum_fields(&c[5]),
            span: span_of(c),
        },
    );

    // <EnumCodeBlock> = "{", (<EnumField>, (",", <EnumField>)*)?, ",", "}"
    let efields_opt = g.opt(vec![nt("EnumFields")]);
    g.rule_with_builder(
        "EnumBody",
        "EnumCodeBlock",
        vec![sym("{"), efields_opt, sym(","), sym("}")],
        |c| match &c[1] {
            ASTNode::Block(fields, _) => ASTNode::Block(fields.clone(), span_of(c)),
            _ => ASTNode::Block(Vec::new(), span_of(c)),
        },
    );
    g.rule_with_builder(
        "EnumFields1",
        "EnumFields",
        vec![nt("EnumField")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "EnumFields+",
        "EnumFields",
        vec![nt("EnumFields"), sym(","), nt("EnumField")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // <EnumField> = <Identifier>, ("(", <Type>, ")")?
    let opt_payload = g.opt(vec![sym("("), nt("Type"), sym(")")]);
    g.rule_with_builder(
        "EnumField",
        "EnumField",
        vec![id(), opt_payload],
        |c| ASTNode::Identifier(id_from_node(&c[0]), span_of(c)),
    );

    // ── <UnionDeclaration> ──
    g.rule_with_builder(
        "UnionDecl",
        "UnionDeclaration",
        vec![
            kw("$type"),
            id(),
            opt_tparams,
            sym("="),
            kw("$union"),
            nt("UnionCodeBlock"),
            opt_semi.clone(),
        ],
        |c| ASTNode::UnionDecl {
            name: id_from_node(&c[1]),
            template_params: extract_template_params(&c[2]),
            fields: extract_union_fields(&c[5]),
            span: span_of(c),
        },
    );

    // <UnionCodeBlock> = "{", (<UnionField>, (",", <UnionField>)*)?, ",", "}"
    let ufields_opt = g.opt(vec![nt("UnionFields")]);
    g.rule_with_builder(
        "UnionBody",
        "UnionCodeBlock",
        vec![sym("{"), ufields_opt, sym(","), sym("}")],
        |c| match &c[1] {
            ASTNode::Block(fields, _) => ASTNode::Block(fields.clone(), span_of(c)),
            _ => ASTNode::Block(Vec::new(), span_of(c)),
        },
    );
    g.rule_with_builder(
        "UnionFields1",
        "UnionFields",
        vec![nt("UnionField")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "UnionFields+",
        "UnionFields",
        vec![nt("UnionFields"), sym(","), nt("UnionField")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // <UnionField> = ("$pub")?, <Identifier>, ":", <Type>
    let opt_pub2 = g.opt(vec![kw("$pub")]);
    g.rule_with_builder(
        "UnionField",
        "UnionField",
        vec![opt_pub2, id(), sym(":"), nt("Type")],
        |c| ASTNode::Identifier(
            format!("{}:{}", id_from_node(&c[1]), id_from_node(&c[3])),
            span_of(c),
        ),
    );

    // ── <TraitDeclaration> ──
    g.rule_with_builder(
        "TraitDecl",
        "TraitDeclaration",
        vec![kw("$trait"), id(), nt("CodeBlock"), opt_semi.clone()],
        |c| ASTNode::TraitDecl {
            name: id_from_node(&c[1]),
            body: Box::new(c[2].clone()),
            span: span_of(c),
        },
    );

    // ── <ImplementDeclaration> ──
    let opt_tparams_impl = g.opt(vec![nt("TemplateParameters")]);
    g.rule_with_builder(
        "ImplDecl",
        "ImplementDeclaration",
        vec![kw("$impl"), opt_tparams_impl.clone(), nt("Type"), nt("CodeBlock")],
        |c| ASTNode::ImplDecl {
            impl_type: type_from_node(&c[2]),
            template_params: extract_template_params(&c[1]),
            trait_name: None,
            body: Box::new(c[3].clone()),
            span: span_of(c),
        },
    );

    // ── <TraitImplementDeclaration> = "$impl", <TemplateParameters>?, <Type>, ":", <Trait>, <CodeBlock> ──
    g.rule_with_builder(
        "TraitImplDecl",
        "TraitImplementDeclaration",
        vec![kw("$impl"), opt_tparams_impl, nt("Type"), sym(":"), nt("Trait"), nt("CodeBlock")],
        |c| ASTNode::ImplDecl {
            impl_type: type_from_node(&c[2]),
            template_params: extract_template_params(&c[1]),
            trait_name: Some(id_from_node(&c[4])),
            body: Box::new(c[5].clone()),
            span: span_of(c),
        },
    );

    // <Trait> = <Identifier>, <TemplateArguments>?
    let opt_targs = g.opt(vec![nt("TemplateArguments")]);
    g.rule_with_builder(
        "Trait",
        "Trait",
        vec![id(), opt_targs],
        |c| ASTNode::Identifier(id_from_node(&c[0]), span_of(c)),
    );

    // ── <TypeAliasDeclaration> ──
    g.rule_with_builder(
        "TypeAlias",
        "TypeAliasDeclaration",
        vec![kw("$type"), id(), sym("="), nt("Type"), sym(";")],
        |c| ASTNode::TypeAlias {
            name: id_from_node(&c[1]),
            aliased_type: type_from_node(&c[3]),
            span: span_of(c),
        },
    );

    // ── <IdentifierAliasDeclaration> = #define, <Identifier>, "=", <Identifier> ──
    g.rule_with_builder(
        "IdAlias",
        "IdentifierAliasDeclaration",
        vec![
            Sym::Exact { ty: TokenType::MacroInstruction, lexeme: "define" },
            id(),
            sym("="),
            id(),
        ],
        |c| ASTNode::AliasDecl {
            name: id_from_node(&c[1]),
            target: id_from_node(&c[3]),
            span: span_of(c),
        },
    );

    // ── <ModuleDeclaration> ──
    g.rule_with_builder(
        "ModuleDecl",
        "ModuleDeclaration",
        vec![kw("$module"), id(), nt("CodeBlock"), opt_semi],
        |c| ASTNode::ModuleDecl {
            name: id_from_node(&c[1]),
            body: Box::new(c[2].clone()),
            span: span_of(c),
        },
    );

    // ── <ModuleAliasDeclaration> = "$module", <Identifier>, "=", <Identifier> ──
    g.rule_with_builder(
        "ModuleAlias",
        "ModuleAliasDeclaration",
        vec![kw("$module"), id(), sym("="), id()],
        |c| ASTNode::AliasDecl {
            name: id_from_node(&c[1]),
            target: id_from_node(&c[3]),
            span: span_of(c),
        },
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 语句 — return / break / continue / defer / if / loop / match
// ══════════════════════════════════════════════════════════════════════════════

/// <Statement> = <VariableDeclaration> | <ConstantDeclaration> |
///               <IfStatement> | <LoopStatement> | <MatchStatement> |
///               <ReturnStatement> | <BreakStatement> | <ContinueStatement> |
///               <DeferStatement> | <ExpressionStatement>
fn add_stmt_rules(g: &mut Grammar) {
    // ── 透传 ──
    g.rule("Stmt->VarDecl", "Statement", vec![nt("VariableDeclaration")]);
    g.rule("Stmt->ConstDecl", "Statement", vec![nt("ConstantDeclaration")]);
    g.rule("Stmt->IfStmt", "Statement", vec![nt("IfStatement")]);
    g.rule("Stmt->LoopStmt", "Statement", vec![nt("LoopStatement")]);
    g.rule("Stmt->MatchStmt", "Statement", vec![nt("MatchStatement")]);
    g.rule("Stmt->ReturnStmt", "Statement", vec![nt("ReturnStatement")]);
    g.rule("Stmt->BreakStmt", "Statement", vec![nt("BreakStatement")]);
    g.rule("Stmt->ContinueStmt", "Statement", vec![nt("ContinueStatement")]);
    g.rule("Stmt->DeferStmt", "Statement", vec![nt("DeferStatement")]);

    // <ExpressionStatement> = <Expression>, ";"
    g.rule_with_builder(
        "Stmt->ExprStmt",
        "Statement",
        vec![nt("Expression"), sym(";")],
        |c| ASTNode::ExprStmt(Box::new(c[0].clone()), span_of(c)),
    );

    // ── <ReturnStatement> = "$return", <Expression>?, ";" ──
    g.rule_with_builder(
        "ReturnStmt",
        "ReturnStatement",
        vec![kw("$return"), nt("Expression"), sym(";")],
        |c| ASTNode::ReturnStmt(Some(Box::new(c[1].clone())), span_of(c)),
    );
    g.rule_with_builder(
        "ReturnStmtVoid",
        "ReturnStatement",
        vec![kw("$return"), sym(";")],
        |c| ASTNode::ReturnStmt(None, span_of(c)),
    );

    // ── <BreakStatement> = "$break", ";" ──
    g.rule_with_builder(
        "BreakStmt",
        "BreakStatement",
        vec![kw("$break"), sym(";")],
        |c| ASTNode::BreakStmt(span_of(c)),
    );

    // ── <ContinueStatement> = "$continue", ";" ──
    g.rule_with_builder(
        "ContinueStmt",
        "ContinueStatement",
        vec![kw("$continue"), sym(";")],
        |c| ASTNode::ContinueStmt(span_of(c)),
    );

    // ── <DeferStatement> = "$defer", <Expression>, ";" ──
    g.rule_with_builder(
        "DeferStmt",
        "DeferStatement",
        vec![kw("$defer"), nt("Expression"), sym(";")],
        |c| ASTNode::DeferStmt(Box::new(c[1].clone()), span_of(c)),
    );

    // ── <IfStatement> = "$if", <Expression>, <CodeBlock>, ("$else", (<CodeBlock> | <IfStatement>))?, ";"? ──
    let opt_else = g.opt(vec![kw("$else"), nt("ElseBranch")]);
    let opt_semi_if = g.opt(vec![sym(";")]);
    g.rule_with_builder(
        "IfStmt",
        "IfStatement",
        vec![kw("$if"), nt("Expression"), nt("CodeBlock"), opt_else, opt_semi_if.clone()],
        |c| ASTNode::IfStmt {
            condition: Box::new(c[1].clone()),
            then_branch: Box::new(c[2].clone()),
            else_branch: if opt_matched(&c[3]) {
                Some(Box::new(opt_at(&c[3], 1).unwrap().clone()))
            } else {
                None
            },
            span: span_of(c),
        },
    );
    g.rule("Else=Block", "ElseBranch", vec![nt("CodeBlock")]);
    g.rule("Else=If", "ElseBranch", vec![nt("IfStatement")]);

    // ── <LoopStatement> = <LoopForStatement> | <LoopWhileStatement> | <LoopCStyleStatement> ──
    g.rule("Loop->For", "LoopStatement", vec![nt("LoopForStatement")]);
    g.rule("Loop->While", "LoopStatement", vec![nt("LoopWhileStatement")]);
    g.rule("Loop->CStyle", "LoopStatement", vec![nt("LoopCStyleStatement")]);

    // <LoopForStatement> = "$loop", <Identifier>, ":", <Range>, <CodeBlock>, ";"?
    g.rule_with_builder(
        "LoopFor",
        "LoopForStatement",
        vec![kw("$loop"), id(), sym(":"), nt("Range"), nt("CodeBlock"), opt_semi_if.clone()],
        |c| ASTNode::LoopStmt {
            init: Some(Box::new(ASTNode::Identifier(id_from_node(&c[1]), span_of(c)))),
            condition: Some(Box::new(c[3].clone())),
            update: None,
            body: Box::new(c[4].clone()),
            span: span_of(c),
        },
    );

    // <LoopWhileStatement> = "$loop", "$if", <Expression>, <CodeBlock>, ";"?
    g.rule_with_builder(
        "LoopWhile",
        "LoopWhileStatement",
        vec![kw("$loop"), kw("$if"), nt("Expression"), nt("CodeBlock"), opt_semi_if.clone()],
        |c| ASTNode::LoopStmt {
            init: None,
            condition: Some(Box::new(c[2].clone())),
            update: None,
            body: Box::new(c[3].clone()),
            span: span_of(c),
        },
    );

    // <LoopCStyleStatement> = "$loop", "(", (<VariableDeclaration> | <Expression>)?, ";", <Expression>?, ";", <Expression>?, ")", <CodeBlock>, ";"?
    let opt_init = g.opt(vec![nt("LoopCStyleInit")]);
    let opt_cond = g.opt(vec![nt("Expression")]);
    let opt_upd = g.opt(vec![nt("Expression")]);
    g.rule_with_builder(
        "LoopCStyle",
        "LoopCStyleStatement",
        vec![
            kw("$loop"),
            sym("("),
            opt_init,
            sym(";"),
            opt_cond,
            sym(";"),
            opt_upd,
            sym(")"),
            nt("CodeBlock"),
            opt_semi_if.clone(),
        ],
        |c| ASTNode::LoopStmt {
            init: opt_at(&c[2], 0).map(|e| Box::new(e.clone())),
            condition: opt_at(&c[4], 0).map(|e| Box::new(e.clone())),
            update: opt_at(&c[6], 0).map(|e| Box::new(e.clone())),
            body: Box::new(c[8].clone()),
            span: span_of(c),
        },
    );
    g.rule("CStyleInit=Var", "LoopCStyleInit", vec![nt("VariableDeclaration")]);
    g.rule("CStyleInit=Expr", "LoopCStyleInit", vec![nt("Expression")]);

    // <Range> = <Expression>, ("..<" | ".."), <Expression>, ("(", <Expression>, ")")?
    let range_op = g.choice(&[vec![sym("..<")], vec![sym("..")]]);
    let opt_step = g.opt(vec![sym("("), nt("Expression"), sym(")")]);
    g.rule_with_builder(
        "Range",
        "Range",
        vec![nt("Expression"), range_op, nt("Expression"), opt_step],
        |c| ASTNode::BinaryExpr {
            op: id_from_node(&c[1]),
            left: Box::new(c[0].clone()),
            right: Box::new(c[2].clone()),
            span: span_of(c),
        },
    );

    // ── <MatchStatement> = "$match", <Expression>, <MatchCodeBlock>, ";"? ──
    g.rule_with_builder(
        "MatchStmt",
        "MatchStatement",
        vec![kw("$match"), nt("Expression"), nt("MatchCodeBlock"), opt_semi_if.clone()],
        |c| ASTNode::MatchStmt {
            scrutinee: Box::new(c[1].clone()),
            arms: extract_match_arms(&c[2]),
            span: span_of(c),
        },
    );

    // <MatchCodeBlock> = "{", <MatchItem>+, "}"
    let match_items = g.plus(vec![nt("MatchItem")]);
    g.rule_with_builder(
        "MatchBody",
        "MatchCodeBlock",
        vec![sym("{"), match_items, sym("}")],
        |c| match &c[1] {
            ASTNode::Block(items, _) => ASTNode::Block(items.clone(), span_of(c)),
            other => ASTNode::Block(vec![other.clone()], span_of(c)),
        },
    );

    // <MatchItem> = (<Expression> | "_"), "=>", <CodeBlock>, ";"?
    g.rule_with_builder(
        "MatchItemExpr",
        "MatchItem",
        vec![nt("Expression"), sym("=>"), nt("CodeBlock"), opt_semi_if.clone()],
        |c| ASTNode::Block(
            vec![c[0].clone(), c[2].clone()],
            span_of(c),
        ),
    );
    g.rule_with_builder(
        "MatchItemWildcard",
        "MatchItem",
        vec![
            Sym::Exact { ty: TokenType::Identifier, lexeme: "_" },
            sym("=>"),
            nt("CodeBlock"),
            opt_semi_if,
        ],
        |c| ASTNode::Block(
            vec![
                ASTNode::Identifier("_".into(), span_of(c)),
                c[2].clone(),
            ],
            span_of(c),
        ),
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 代码块
// ══════════════════════════════════════════════════════════════════════════════

/// <CodeBlock>      = "{", <Statement>*, <Expression>?, "}"
/// <UnsafeCodeBlock> = "$unsafe", <CodeBlock>
fn add_block_rules(g: &mut Grammar) {
    // <CodeBlock> = "{", <Statement>*, <Expression>?, "}"
    let stmts = g.star(vec![nt("Statement")]);
    let opt_tail_expr = g.opt(vec![nt("Expression")]);
    g.rule_with_builder(
        "Block",
        "CodeBlock",
        vec![sym("{"), stmts, opt_tail_expr, sym("}")],
        |c| {
            let mut all = decls_from_node(&c[1]);
            if opt_matched(&c[2]) {
                all.push(opt_at(&c[2], 0).unwrap().clone());
            }
            ASTNode::Block(all, span_of(c))
        },
    );

    // <UnsafeCodeBlock> = "$unsafe", <CodeBlock>
    g.rule_with_builder(
        "UnsafeBlock",
        "CodeBlock",
        vec![kw("$unsafe"), nt("CodeBlock")],
        |c| c[1].clone(),
    );
}

// ══════════════════════════════════════════════════════════════════════════════
// 表达式层级 — 按 EBNF Expression / Expression13..Expression1
// 对应优先级由低到高排列
// ══════════════════════════════════════════════════════════════════════════════

/// <Expression>   = <Expression13>, ("=" | "<-"), <Expression> | <Expression13>   (赋值/移动, 右结合)
/// <Expression13> = <Expression13>, "||", <Expression12> | <Expression12>         (逻辑或)
/// <Expression12> = <Expression12>, "&&", <Expression11> | <Expression11>         (逻辑与)
/// <Expression11> = <Expression11>, ("==" | "!="), <Expression10> | <Expression10> (相等)
/// <Expression10> = <Expression10>, ("<" | ">" | "<=" | ">="), <Expression9> | <Expression9> (关系)
/// <Expression9>  = <Expression9>, ("|" | "^"), <Expression8> | <Expression8>      (按位或/异或)
/// <Expression8>  = <Expression8>, "&", <Expression7> | <Expression7>              (按位与)
/// <Expression7>  = <Expression7>, ("<<" | ">>"), <Expression6> | <Expression6>    (位移)
/// <Expression6>  = <Expression6>, ("+" | "-"), <Expression5> | <Expression5>      (加减)
/// <Expression5>  = <Expression5>, ("*" | "/" | "//" | "%" | "%%"), <Expression4> | <Expression4> (乘除取模)
/// <Expression4>  = <Expression3>, "**", <Expression4> | <Expression3>              (幂, 右结合)
/// <Expression3>  = <PrefixOp>, <Expression3> | <Expression2>                       (一元前缀)
/// <Expression2>  = 后缀调用 / 后缀运算符 + <Expression1>                           (后缀)
/// <Expression1>  = 原子表达式                                                      (原子)
fn add_expression_rules(g: &mut Grammar) {
    // ═══════════════════════════════════════════════════════════════
    // <Expression>：赋值/移动（右结合）
    // ═══════════════════════════════════════════════════════════════
    g.rule_with_builder(
        "Assign",
        "Expression",
        vec![nt("Expression"), sym("="), nt("Expression13")],
        |c| build_assign(&c[0], &c[2]),
    );
    g.rule_with_builder(
        "Move",
        "Expression",
        vec![nt("Expression"), sym("<-"), nt("Expression13")],
        |c| build_move(&c[0], &c[2]),
    );
    g.rule("Expr->E13", "Expression", vec![nt("Expression13")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression13>：||
    // ═══════════════════════════════════════════════════════════════
    let e13_op = g.choice(&[vec![sym("||")]]);
    g.rule_with_builder(
        "E13",
        "Expression13",
        vec![nt("Expression13"), e13_op.clone(), nt("Expression12")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E13->E12", "Expression13", vec![nt("Expression12")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression12>：&&
    // ═══════════════════════════════════════════════════════════════
    let e12_op = g.choice(&[vec![sym("&&")]]);
    g.rule_with_builder(
        "E12",
        "Expression12",
        vec![nt("Expression12"), e12_op.clone(), nt("Expression11")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E12->E11", "Expression12", vec![nt("Expression11")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression11>：== !=
    // ═══════════════════════════════════════════════════════════════
    let e11_ops = g.choice(&[vec![sym("==")], vec![sym("!=")]]);
    g.rule_with_builder(
        "E11",
        "Expression11",
        vec![nt("Expression11"), e11_ops.clone(), nt("Expression10")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E11->E10", "Expression11", vec![nt("Expression10")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression10>：< > <= >=
    // ═══════════════════════════════════════════════════════════════
    let e10_ops = g.choice(&[
        vec![sym("<")],
        vec![sym(">")],
        vec![sym("<=")],
        vec![sym(">=")],
    ]);
    g.rule_with_builder(
        "E10",
        "Expression10",
        vec![nt("Expression10"), e10_ops.clone(), nt("Expression9")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E10->E9", "Expression10", vec![nt("Expression9")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression9>：| ^
    // ═══════════════════════════════════════════════════════════════
    let e9_ops = g.choice(&[vec![sym("|")], vec![sym("^")]]);
    g.rule_with_builder(
        "E9",
        "Expression9",
        vec![nt("Expression9"), e9_ops.clone(), nt("Expression8")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E9->E8", "Expression9", vec![nt("Expression8")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression8>：&
    // ═══════════════════════════════════════════════════════════════
    let e8_op = g.choice(&[vec![sym("&")]]);
    g.rule_with_builder(
        "E8",
        "Expression8",
        vec![nt("Expression8"), e8_op.clone(), nt("Expression7")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E8->E7", "Expression8", vec![nt("Expression7")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression7>：<< >>
    // ═══════════════════════════════════════════════════════════════
    let e7_ops = g.choice(&[vec![sym("<<")], vec![sym(">>")]]);
    g.rule_with_builder(
        "E7",
        "Expression7",
        vec![nt("Expression7"), e7_ops.clone(), nt("Expression6")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E7->E6", "Expression7", vec![nt("Expression6")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression6>：+ -
    // ═══════════════════════════════════════════════════════════════
    let e6_ops = g.choice(&[vec![sym("+")], vec![sym("-")]]);
    g.rule_with_builder(
        "E6",
        "Expression6",
        vec![nt("Expression6"), e6_ops.clone(), nt("Expression5")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E6->E5", "Expression6", vec![nt("Expression5")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression5>：* / // % %%
    // ═══════════════════════════════════════════════════════════════
    let e5_ops = g.choice(&[
        vec![sym("*")],
        vec![sym("/")],
        vec![sym("//")],
        vec![sym("%")],
        vec![sym("%%")],
    ]);
    g.rule_with_builder(
        "E5",
        "Expression5",
        vec![nt("Expression5"), e5_ops.clone(), nt("Expression4")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E5->E4", "Expression5", vec![nt("Expression4")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression4>：** (右结合)
    // ═══════════════════════════════════════════════════════════════
    g.rule_with_builder(
        "E4",
        "Expression4",
        vec![nt("Expression3"), sym("**"), nt("Expression4")],
        |c| binop(&c[0], &c[1], &c[2]),
    );
    g.rule("E4->E3", "Expression4", vec![nt("Expression3")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression3>：一元前缀 - ! ~ ++ -- & ^
    // ═══════════════════════════════════════════════════════════════
    let e3_ops = g.choice(&[
        vec![sym("-")],
        vec![sym("!")],
        vec![sym("~")],
        vec![sym("++")],
        vec![sym("--")],
        vec![sym("&")],
        vec![sym("^")],
    ]);
    g.rule_with_builder(
        "E3",
        "Expression3",
        vec![e3_ops.clone(), nt("Expression3")],
        |c| ASTNode::UnaryExpr {
            op: id_from_node(&c[0]),
            operand: Box::new(c[1].clone()),
            span: span_of(c),
        },
    );
    g.rule("E3->E2", "Expression3", vec![nt("Expression2")]);

    // ═══════════════════════════════════════════════════════════════
    // <Expression2>：后缀 — 每个有不同结构，保持独立规则
    // ═══════════════════════════════════════════════════════════════
    // 函数调用: <Expression2>, "(", <Arguments>?, ")"
    g.rule_with_builder(
        "Call",
        "Expression2",
        vec![nt("Expression2"), sym("("), nt("Arguments"), sym(")")],
        |c| ASTNode::CallExpr {
            callee: Box::new(c[0].clone()),
            args: args_from_node(&c[2]),
            span: span_of(c),
        },
    );

    // 索引: <Expression2>, "[", <Expression>, "]"
    g.rule_with_builder(
        "Index",
        "Expression2",
        vec![nt("Expression2"), sym("["), nt("Expression"), sym("]")],
        |c| ASTNode::BinaryExpr {
            op: "[]".into(),
            left: Box::new(c[0].clone()),
            right: Box::new(c[2].clone()),
            span: span_of(c),
        },
    );

    // 字段访问: <Expression2>, ".", <Identifier>
    g.rule_with_builder(
        "Field",
        "Expression2",
        vec![nt("Expression2"), sym("."), id()],
        |c| ASTNode::FieldAccess {
            object: Box::new(c[0].clone()),
            field: id_from_node(&c[2]),
            span: span_of(c),
        },
    );

    // 作用域访问: <Expression2>, "::", <Identifier>
    g.rule_with_builder(
        "Scope",
        "Expression2",
        vec![nt("Expression2"), sym("::"), id()],
        |c| ASTNode::FieldAccess {
            object: Box::new(c[0].clone()),
            field: id_from_node(&c[2]),
            span: span_of(c),
        },
    );

    // 后缀 ++ / --: <Expression2>, ("++" | "--")
    g.rule_with_builder(
        "PostInc",
        "Expression2",
        vec![nt("Expression2"), sym("++")],
        |c| ASTNode::UnaryExpr {
            op: "++".into(),
            operand: Box::new(c[0].clone()),
            span: span_of(c),
        },
    );
    g.rule_with_builder(
        "PostDec",
        "Expression2",
        vec![nt("Expression2"), sym("--")],
        |c| ASTNode::UnaryExpr {
            op: "--".into(),
            operand: Box::new(c[0].clone()),
            span: span_of(c),
        },
    );

    // 后缀解引用: <Expression2>, "^"
    g.rule_with_builder(
        "Deref",
        "Expression2",
        vec![nt("Expression2"), sym("^")],
        |c| ASTNode::UnaryExpr {
            op: "^".into(),
            operand: Box::new(c[0].clone()),
            span: span_of(c),
        },
    );

    // 降级到原子: <Expression2> | <Expression1>
    g.rule("E2->E1", "Expression2", vec![nt("Expression1")]);

    // ── <Arguments> = <Argument>, (",", <Argument>)* ──
    // 其中 <Argument> = <Expression>
    // Args → ε | Expr | Args , Expr
    g.rule_with_builder(
        "Args=eps",
        "Arguments",
        vec![eps()],
        |c| ASTNode::Block(Vec::new(), span_of(c)),
    );
    g.rule_with_builder(
        "Args1",
        "Arguments",
        vec![nt("Expression")],
        |c| ASTNode::Block(vec![c[0].clone()], span_of(c)),
    );
    g.rule_with_builder(
        "Args+",
        "Arguments",
        vec![nt("Arguments"), sym(","), nt("Expression")],
        |c| append_stmt(&c[0], &c[2]),
    );

    // ═══════════════════════════════════════════════════════════════
    // <Expression1>：原子表达式
    // ═══════════════════════════════════════════════════════════════
    // <Literal> | <Identifier> | "_" | "(" <Expression> ")" | <CodeBlock>
    g.rule_with_builder("E1=int", "Expression1", vec![int()], |c| c[0].clone());
    g.rule_with_builder("E1=dec", "Expression1", vec![dec()], |c| c[0].clone());
    g.rule_with_builder("E1=str", "Expression1", vec![str_lit()], |c| c[0].clone());
    g.rule_with_builder("E1=char", "Expression1", vec![char_lit()], |c| c[0].clone());
    g.rule_with_builder("E1=id", "Expression1", vec![id()], |c| c[0].clone());
    g.rule_with_builder(
        "E1=_",
        "Expression1",
        vec![Sym::Exact { ty: TokenType::Identifier, lexeme: "_" }],
        |c| ASTNode::Identifier("_".into(), span_of(c)),
    );
    g.rule_with_builder(
        "E1=(E)",
        "Expression1",
        vec![sym("("), nt("Expression"), sym(")")],
        |c| c[1].clone(),
    );
    g.rule_with_builder("E1=Block", "Expression1", vec![nt("CodeBlock")], |c| c[0].clone());
}

// ══════════════════════════════════════════════════════════════════════════════
// AST 构建辅助函数
// ══════════════════════════════════════════════════════════════════════════════

/// 通用二元运算符 AST 构建
fn binop(left: &ASTNode, op_node: &ASTNode, right: &ASTNode) -> ASTNode {
    ASTNode::BinaryExpr {
        op: id_from_node(op_node),
        left: Box::new(left.clone()),
        right: Box::new(right.clone()),
        span: Span::ZERO,
    }
}

/// 向语句列表追加一条语句
fn append_stmt(list: &ASTNode, stmt: &ASTNode) -> ASTNode {
    let mut v = decls_from_node(list);
    v.push(stmt.clone());
    ASTNode::Block(v, Span::ZERO)
}

/// 构建赋值节点
fn build_assign(left: &ASTNode, right: &ASTNode) -> ASTNode {
    let target = id_from_node(left);
    ASTNode::AssignExpr { target, value: Box::new(right.clone()), span: Span::ZERO }
}

/// 构建移动节点
fn build_move(left: &ASTNode, right: &ASTNode) -> ASTNode {
    let target = id_from_node(left);
    ASTNode::MoveExpr { target, value: Box::new(right.clone()), span: Span::ZERO }
}

/// 向现有列表追加项并返回新 Block
fn append_to_block(items: &[ASTNode], item: &ASTNode, span: Span) -> ASTNode {
    let mut v = items.to_vec();
    v.push(item.clone());
    ASTNode::Block(v, span)
}

/// 从 opt(TemplateParameters) 中提取模板参数列表
fn extract_template_params(node: &ASTNode) -> Vec<TemplateParam> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Identifier(name, _) => Some(TemplateParam { name: name.clone(), is_variadic: false }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 从 opt(| $throw ThrowList) 中提取抛出类型列表
fn extract_throw_types(node: &ASTNode) -> Vec<Type> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Identifier(name, _) => Some(Type { name: name.clone() }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 从 opt(FunctionContract) 中提取契约
fn extract_contract(node: &ASTNode) -> Option<FnContract> {
    match node {
        ASTNode::Block(items, _) if items.len() >= 2 => Some(FnContract {
            require: Some(Box::new(items[0].clone())),
            ensure: Some(Box::new(items[1].clone())),
        }),
        _ => None,
    }
}

/// 从 StructCodeBlock Block 中提取字段列表
fn extract_struct_fields(node: &ASTNode) -> Vec<StructField> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Identifier(encoded, _) => {
                    // 编码格式: "name:Type" 或 "pub name:Type"
                    if let Some(colon) = encoded.find(':') {
                        Some(StructField {
                            name: encoded[..colon].to_string(),
                            field_type: Type { name: encoded[colon+1..].to_string() },
                            is_pub: false,  // TODO: $pub 尚未解码
                        })
                    } else { None }
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 从 StructContract 中提取不变量表达式
fn extract_invariant(node: &ASTNode) -> Option<Box<ASTNode>> {
    match node {
        ASTNode::Block(_, _) => None,
        other => Some(Box::new(other.clone())),
    }
}

/// 从 EnumCodeBlock Block 中提取枚举字段列表
fn extract_enum_fields(node: &ASTNode) -> Vec<EnumField> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Identifier(name, _) => Some(EnumField { name: name.clone(), payload: None }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 从 UnionCodeBlock Block 中提取联合体字段列表
fn extract_union_fields(node: &ASTNode) -> Vec<UnionField> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Identifier(encoded, _) => {
                    if let Some(colon) = encoded.find(':') {
                        Some(UnionField {
                            name: encoded[..colon].to_string(),
                            field_type: Type { name: encoded[colon+1..].to_string() },
                            is_pub: false,
                        })
                    } else { None }
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 从 MatchCodeBlock Block 中提取匹配臂列表
fn extract_match_arms(node: &ASTNode) -> Vec<MatchArm> {
    match node {
        ASTNode::Block(items, _) => items.iter()
            .filter_map(|item| match item {
                ASTNode::Block(pair, _) if pair.len() >= 2 => Some(MatchArm {
                    pattern: Box::new(pair[0].clone()),
                    body: Box::new(pair[1].clone()),
                }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// 测试
// ══════════════════════════════════════════════════════════════════════════════

// 注：旧测试中的非终结符名称已随 EBNF 重命名变化（如 Expr→Expression, Stmt→Statement, Block→CodeBlock）。
// 测试逻辑保持不变，所有解析测试仍然有效。

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::lexer::token::{Token, TokenType};

    fn token(ty: TokenType, lex: &str, line: usize, col: usize) -> Token {
        Token::new(ty, lex.to_string(), line, col, 0)
    }

    fn id_tok(name: &str) -> Token {
        token(TokenType::Identifier, name, 1, 1)
    }

    fn kw_tok(name: &str) -> Token {
        token(TokenType::Keyword, name, 1, 1)
    }

    fn sym_tok(s: &str) -> Token {
        token(TokenType::Symbol, s, 1, 1)
    }

    fn int_tok(n: &str) -> Token {
        token(TokenType::Integral, n, 1, 1)
    }

    fn eof_tok() -> Token {
        Token {
            token_type: TokenType::EndOfFile,
            lexeme: String::new(),
            id: None,
            line: 1,
            column: 1,
            position: 0,
        }
    }

    fn parse_tokens(tokens: &[Token]) -> (ASTNode, Vec<Diagnostic>) {
        let g = make_bright_grammar();
        let mut parser = EarleyParser::new(&g);
        parser.parse(tokens)
    }

    // ═══════════════════════════════════════════════════════════════════
    // 简单表达式
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_simple_addition() {
        let tokens = vec![
            int_tok("1"),
            sym_tok("+"),
            int_tok("2"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        if let ASTNode::Program(decls, _) = &ast {
            assert_eq!(decls.len(), 1);
            if let ASTNode::ExprStmt(expr, _) = &decls[0] {
                match expr.as_ref() {
                    ASTNode::BinaryExpr { op, .. } => assert_eq!(op, "+"),
                    _ => panic!("期望 BinaryExpr, 实际: {:?}", expr),
                }
            } else {
                panic!("期望 ExprStmt, 实际: {:?}", decls[0]);
            }
        } else {
            panic!("期望 Program, 实际: {:?}", ast);
        }
    }

    #[test]
    fn test_left_recursion_three_terms() {
        let tokens = vec![
            int_tok("1"),
            sym_tok("+"),
            int_tok("2"),
            sym_tok("+"),
            int_tok("3"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("左递归 AST: {:#?}", ast);
    }

    #[test]
    fn test_nested_left_recursion() {
        let tokens = vec![
            int_tok("1"),
            sym_tok("+"),
            int_tok("2"),
            sym_tok("*"),
            int_tok("3"),
            sym_tok("-"),
            int_tok("4"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("嵌套左递归 AST (1+2*3-4): {:#?}", ast);
    }

    #[test]
    fn test_parens() {
        let tokens = vec![
            sym_tok("("),
            int_tok("1"),
            sym_tok("+"),
            int_tok("2"),
            sym_tok(")"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
    }

    #[test]
    fn test_comparison_chain() {
        let tokens = vec![
            int_tok("1"),
            sym_tok("<"),
            int_tok("2"),
            sym_tok("&&"),
            int_tok("3"),
            sym_tok(">"),
            int_tok("0"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("比较链 AST: {:#?}", ast);
    }

    #[test]
    fn test_unary_expression() {
        let tokens = vec![
            sym_tok("-"),
            sym_tok("!"),
            int_tok("5"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("一元表达式 AST: {:#?}", ast);
    }

    // ═══════════════════════════════════════════════════════════════════
    // 变量声明
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_simple_var_decl() {
        let tokens = vec![kw_tok("$var"), id_tok("x"), sym_tok(";"), eof_tok()];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("变量声明 AST: {:#?}", ast);
    }

    #[test]
    fn test_var_decl_with_init() {
        let tokens = vec![
            kw_tok("$var"),
            id_tok("y"),
            sym_tok("="),
            int_tok("42"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
    }

    // ═══════════════════════════════════════════════════════════════════
    // 函数声明
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_simple_fn_decl() {
        let tokens = vec![
            kw_tok("$fn"),
            id_tok("main"),
            sym_tok("("),
            sym_tok(")"),
            sym_tok("->"),
            id_tok("i32"),
            sym_tok("{"),
            sym_tok("}"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("函数声明 AST: {:#?}", ast);
    }

    #[test]
    fn test_fn_decl_with_params() {
        let tokens = vec![
            kw_tok("$fn"),
            id_tok("add"),
            sym_tok("("),
            id_tok("a"),
            sym_tok(":"),
            id_tok("i32"),
            sym_tok(","),
            id_tok("b"),
            sym_tok(":"),
            id_tok("i32"),
            sym_tok(")"),
            sym_tok("->"),
            id_tok("i32"),
            sym_tok("{"),
            kw_tok("$return"),
            id_tok("a"),
            sym_tok("+"),
            id_tok("b"),
            sym_tok(";"),
            sym_tok("}"),
            eof_tok(),
        ];
        let (ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
        println!("带参函数 AST: {:#?}", ast);
    }

    // ═══════════════════════════════════════════════════════════════════
    // 控制流语句
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_if_stmt() {
        let tokens = vec![
            kw_tok("$if"),
            id_tok("x"),
            sym_tok(">"),
            int_tok("0"),
            sym_tok("{"),
            kw_tok("$return"),
            id_tok("x"),
            sym_tok(";"),
            sym_tok("}"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
    }

    #[test]
    fn test_if_else_stmt() {
        let tokens = vec![
            kw_tok("$if"),
            id_tok("cond"),
            sym_tok("{"),
            kw_tok("$return"),
            int_tok("1"),
            sym_tok(";"),
            sym_tok("}"),
            kw_tok("$else"),
            sym_tok("{"),
            kw_tok("$return"),
            int_tok("0"),
            sym_tok(";"),
            sym_tok("}"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
    }

    // ═══════════════════════════════════════════════════════════════════
    // 结构体/模块等声明
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_struct_decl() {
        // <StructDeclaration> = $type id = $struct <StructCodeBlock>
        let tokens = vec![
            kw_tok("$type"),
            id_tok("Point"),
            sym_tok("="),
            kw_tok("$struct"),
            sym_tok("{"),
            sym_tok(","),
            sym_tok("}"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(errors.is_empty(), "不应有错: {:?}", errors);
    }

    // ═══════════════════════════════════════════════════════════════════
    // 错误恢复
    // ═══════════════════════════════════════════════════════════════════

    #[test]
    fn test_error_recovery_missing_operand() {
        let tokens = vec![int_tok("1"), sym_tok("+"), sym_tok(";"), eof_tok()];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(!errors.is_empty(), "应有解析错误");
    }

    #[test]
    fn test_error_recovery_unexpected_token() {
        let tokens = vec![
            int_tok("1"),
            sym_tok("$"),
            int_tok("2"),
            sym_tok(";"),
            eof_tok(),
        ];
        let (_ast, errors) = parse_tokens(&tokens);
        assert!(!errors.is_empty(), "应有解析错误");
    }

    // ═══════════════════════════════════════════════════════════════════
    // 间接左递归（A ↔ B 相互递归）
    // ═══════════════════════════════════════════════════════════════════

    fn make_indirect_left_rec_grammar() -> Grammar {
        use crate::process::lexer::token::TokenType;
        let mut g = Grammar::new("S");
        g.rule_with_builder("S->A$", "S", vec![nt("A"), eof()], |c| c[0].clone());
        g.rule_with_builder(
            "A->Bx",
            "A",
            vec![
                nt("B"),
                Sym::Exact { ty: TokenType::Identifier, lexeme: "x" },
            ],
            |c| ASTNode::BinaryExpr {
                op: "ABx".into(),
                left: Box::new(c[0].clone()),
                right: Box::new(c[1].clone()),
                span: Span::ZERO,
            },
        );
        g.rule_with_builder(
            "A->a",
            "A",
            vec![Sym::Exact { ty: TokenType::Identifier, lexeme: "a" }],
            |c| c[0].clone(),
        );
        g.rule_with_builder(
            "B->Ay",
            "B",
            vec![
                nt("A"),
                Sym::Exact { ty: TokenType::Identifier, lexeme: "y" },
            ],
            |c| ASTNode::BinaryExpr {
                op: "BAy".into(),
                left: Box::new(c[0].clone()),
                right: Box::new(c[1].clone()),
                span: Span::ZERO,
            },
        );
        g.rule_with_builder(
            "B->b",
            "B",
            vec![Sym::Exact { ty: TokenType::Identifier, lexeme: "b" }],
            |c| c[0].clone(),
        );
        g
    }

    #[test]
    fn test_indirect_left_recursion_ayx() {
        let g = make_indirect_left_rec_grammar();
        let tokens = vec![
            token(TokenType::Identifier, "a", 1, 1),
            token(TokenType::Identifier, "y", 1, 3),
            token(TokenType::Identifier, "x", 1, 5),
            token(TokenType::EndOfFile, "", 1, 6),
        ];
        let mut parser = EarleyParser::new(&g);
        let (_ast, errors) = parser.parse(&tokens);
        assert!(errors.is_empty(), "间接左递归不应有错: {:?}", errors);
    }

    #[test]
    fn test_indirect_left_recursion_bx() {
        let g = make_indirect_left_rec_grammar();
        let tokens = vec![
            token(TokenType::Identifier, "b", 1, 1),
            token(TokenType::Identifier, "x", 1, 3),
            token(TokenType::EndOfFile, "", 1, 4),
        ];
        let mut parser = EarleyParser::new(&g);
        let (_ast, errors) = parser.parse(&tokens);
        assert!(errors.is_empty(), "'b x' 不应有错: {:?}", errors);
    }

    // ═══════════════════════════════════════════════════════════════════
    // ε-产生式 + 左递归
    // ═══════════════════════════════════════════════════════════════════

    fn make_epsilon_left_rec_grammar() -> Grammar {
        let mut g = Grammar::new("S");
        g.rule_with_builder("S->L$", "S", vec![nt("L"), eof()], |c| c[0].clone());
        g.rule_with_builder("L->L+int", "L", vec![nt("L"), sym("+"), int()], |c| {
            c[2].clone()
        });
        g.rule_with_builder("L->eps", "L", vec![eps()], |_| ASTNode::Block(Vec::new(), Span::ZERO));
        g
    }

    #[test]
    fn test_epsilon_left_recursion_empty_input() {
        let g = make_epsilon_left_rec_grammar();
        let tokens = vec![token(TokenType::EndOfFile, "", 1, 1)];
        let mut parser = EarleyParser::new(&g);
        let (_ast, errors) = parser.parse(&tokens);
        assert!(errors.is_empty(), "空输入不应有错: {:?}", errors);
    }

    #[test]
    fn test_epsilon_left_recursion_leading_plus() {
        let g = make_epsilon_left_rec_grammar();
        let tokens = vec![
            token(TokenType::Symbol, "+", 1, 1),
            token(TokenType::Integral, "1", 1, 3),
            token(TokenType::Symbol, "+", 1, 5),
            token(TokenType::Integral, "2", 1, 7),
            token(TokenType::EndOfFile, "", 1, 9),
        ];
        let mut parser = EarleyParser::new(&g);
        let (_ast, errors) = parser.parse(&tokens);
        assert!(errors.is_empty(), "ε+左递归下 '+' 开头应合法: {:?}", errors);
    }
}

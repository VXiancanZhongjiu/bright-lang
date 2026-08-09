//! Earley 解析引擎
//!
//! 特性：
//! - 支持全部 CFG（包括左递归、歧义文法）
//! - 改语法 = 改 Grammar 规则表，引擎逻辑零改动
//! - 错误恢复：自动强制推进非法 token，报告"此处预期 A, B, C，实际得到 X"
//! - AST 构建通过每条产生式的回调函数完成，直接产出 ASTNode

use super::ast::{ASTNode, Diagnostic, Type, Param, Span};
use crate::process::lexer::token::{Token, TokenType};
use std::collections::{HashMap, HashSet};

// ══════════════════════════════════════════════════════════════════════════════
// 文法符号
// ══════════════════════════════════════════════════════════════════════════════

/// 文法符号：终结符（匹配 token）或非终结符（展开为产生式）
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Sym {
    /// 精确匹配 — TokenType + lexeme 都相等（如 Builtin + "fn"、Symbol + "("）
    Exact { ty: TokenType, lexeme: &'static str },
    /// 按 TokenType 匹配任意同类 token（如任意 Identifier、任意 Integral）
    AnyOf(TokenType),
    /// 非终结符
    NonTerm(&'static str),
    /// ε-产生式（空串），始终匹配
    Epsilon,
    /// 排除集：匹配 inner，但排除 lexeme 在 exclude 列表中的 token
    Except { inner: Box<Sym>, exclude: Vec<&'static str> },
}

impl Sym {
    /// 排除指定词素：`id().except(&["_"])` — 匹配 <标识符> 但排除 `_`
    pub fn except(self, exclude: &'static [&'static str]) -> Sym {
        Sym::Except { inner: Box::new(self), exclude: exclude.to_vec() }
    }

    /// 该符号是否是"在当前位置期望出现"的候选 — 用于错误消息
    fn terminal_name(&self) -> Option<String> {
        match self {
            Sym::Exact { ty: TokenType::EndOfFile, .. } => Some("<EOF>".to_string()),
            Sym::Exact { lexeme, .. } => Some(format!("'{}'", lexeme)),
            Sym::AnyOf(ty) => Some(type_label(*ty).to_string()),
            Sym::Except { inner, exclude } => {
                let name = inner.terminal_name()?;
                let excluded: Vec<_> = exclude.iter().map(|s| format!("'{s}'")).collect();
                Some(format!("{name}（不含 {}）", excluded.join("、")))
            }
            Sym::NonTerm(_) | Sym::Epsilon => None,
        }
    }

    /// 判断一个 token 是否匹配此符号
    fn matches_token(&self, tok: &Token) -> bool {
        match self {
            Sym::Exact { ty, lexeme } => tok.token_type == *ty && tok.lexeme == *lexeme,
            Sym::AnyOf(ty) => tok.token_type == *ty,
            Sym::Except { inner, exclude } => {
                inner.matches_token(tok) && !exclude.iter().any(|ex| *ex == tok.lexeme)
            }
            Sym::Epsilon | Sym::NonTerm(_) => false,
        }
    }
}

/// TokenType → 人类可读的标签
fn type_label(ty: TokenType) -> &'static str {
    match ty {
        TokenType::Identifier => "<标识符>",
        TokenType::Keyword => "<关键字>",
        TokenType::Builtin => "<内置标识符>",
        TokenType::Integral => "<整数>",
        TokenType::Decimal => "<小数>",
        TokenType::String => "<字符串>",
        TokenType::Char => "<字符>",
        TokenType::Symbol => "<符号>",
        TokenType::EndOfFile => "<EOF>",
        _ => "<token>",
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// 产生式（规则）
// ══════════════════════════════════════════════════════════════════════════════

/// 一条 BNF 产生式：LHS → RHS
#[derive(Debug, Clone)]
pub struct Rule {
    pub name: String,
    pub lhs: &'static str,
    pub rhs: Vec<Sym>,
}

/// AST 构建回调
pub type Builder = fn(&[ASTNode]) -> ASTNode;

// ══════════════════════════════════════════════════════════════════════════════
// 文法
// ══════════════════════════════════════════════════════════════════════════════

pub struct Grammar {
    /// 全部产生式
    pub rules: Vec<Rule>,
    /// 每个非终结符 → 它在 rules 中作为 LHS 的规则索引列表（用于 PREDICT）
    lhs_map: HashMap<&'static str, Vec<usize>>,
    /// 每个规则索引 → AST 构建回调
    builders: Vec<Option<Builder>>,
    /// 起始符
    start: &'static str,
    /// nullable 优化：能推导出 ε 的非终结符集合（惰性计算）
    nullable: std::sync::OnceLock<HashSet<&'static str>>,
    /// 组合子用：生成唯一中间非终结符名的计数器
    combinator_counter: usize,
}

impl Grammar {
    pub fn new(start: &'static str) -> Self {
        Grammar {
            rules: Vec::new(), lhs_map: HashMap::new(),
            builders: Vec::new(), start,
            nullable: std::sync::OnceLock::new(),
            combinator_counter: 0,
        }
    }

    /// 起始符名称
    pub fn start_symbol(&self) -> &'static str {
        self.start
    }

    /// 添加一条产生式（无 AST 构建器，默认透传单个子节点）
    pub fn rule(&mut self, name: &str, lhs: &'static str, rhs: Vec<Sym>) -> &mut Self {
        let idx = self.rules.len();
        self.lhs_map.entry(lhs).or_default().push(idx);
        self.rules.push(Rule { name: name.to_string(), lhs, rhs });
        self.builders.push(None);
        self
    }

    /// 添加一条带 AST 构建器的产生式
    pub fn rule_with_builder(
        &mut self,
        name: &str,
        lhs: &'static str,
        rhs: Vec<Sym>,
        builder: fn(&[ASTNode]) -> ASTNode,
    ) -> &mut Self {
        let idx = self.rules.len();
        self.lhs_map.entry(lhs).or_default().push(idx);
        self.rules.push(Rule { name: name.to_string(), lhs, rhs });
        self.builders.push(Some(builder));
        self
    }

    /// 获取某非终结符的全部产生式索引
    pub fn rules_of(&self, nt: &str) -> &[usize] {
        self.lhs_map.get(nt).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 调用某个产生式的 AST 构建器
    fn build_ast(&self, rule_idx: usize, children: &[ASTNode]) -> ASTNode {
        match &self.builders[rule_idx] {
            Some(b) => b(children),
            None => {
                if children.len() == 1 {
                    children[0].clone()
                } else {
                    ASTNode::Block(children.to_vec(), Span::ZERO)
                }
            }
        }
    }

    /// Leo 优化：检查非终结符 nt 是否是 rule_idx 的 RHS 最后一个符号
    fn is_last_in_rule(&self, rule_idx: usize, nt: &str) -> bool {
        self.rules[rule_idx].rhs.last().map_or(false, |sym| {
            matches!(sym, Sym::NonTerm(n) if *n == nt)
        })
    }

    // ── nullable 优化 ──

    /// 非终结符 nt 是否能推导出 ε
    pub fn is_nullable(&self, nt: &str) -> bool {
        self.nullable_set().contains(nt)
    }

    /// 惰性计算 nullable 集合
    fn nullable_set(&self) -> &HashSet<&'static str> {
        self.nullable.get_or_init(|| Self::compute_nullable(&self.rules))
    }

    /// 不动点算法计算所有可推导 ε 的非终结符
    fn compute_nullable(rules: &[Rule]) -> HashSet<&'static str> {
        let mut nullable: HashSet<&'static str> = HashSet::new();
        loop {
            let mut changed = false;
            for rule in rules {
                if nullable.contains(rule.lhs) { continue; }
                // 产生式 RHS 所有符号都可推导 ε → LHS 也可推导 ε
                let all_nullable = rule.rhs.iter().all(|sym| match sym {
                    Sym::Epsilon => true,
                    Sym::NonTerm(nt) => nullable.contains(nt),
                    _ => false,
                });
                if all_nullable {
                    nullable.insert(rule.lhs);
                    changed = true;
                }
            }
            if !changed { break; }
        }
        nullable
    }

    /// 找到 nt 的 ε-产生式索引（用于构建 AST）
    fn find_epsilon_rule(&self, nt: &str) -> Option<usize> {
        self.rules_of(nt).iter().find(|&&idx| {
            matches!(self.rules[idx].rhs.as_slice(), [Sym::Epsilon])
        }).copied()
    }

    // ── EBNF 组合子：自动展开 ? * + | 为多条 BNF 规则 ──

    /// 生成唯一中间非终结符名（Box::leak 保证 'static，Program 生命周期内无泄漏问题）
    fn fresh_nt(&mut self, hint: &str) -> &'static str {
        let name = format!("_ebnf_{}_{}", hint, self.combinator_counter);
        self.combinator_counter += 1;
        Box::leak(name.into_boxed_str())
    }

    /// 可选：`A?` → 展开为 `_opt → A | ε`
    /// 返回中间非终结符，可在主规则 RHS 中引用。
    /// 匹配时返回 `Block([...A 的内容...])`，不匹配时返回 `Block([])`。
    pub fn opt(&mut self, syms: Vec<Sym>) -> Sym {
        let nt = self.fresh_nt("opt");
        self.rule_with_builder(&format!("{}_some", nt), nt, syms,
            |c| ASTNode::Block(c.to_vec(), Span::ZERO));
        self.rule_with_builder(&format!("{}_none", nt), nt, vec![eps()],
            |_| ASTNode::Block(Vec::new(), Span::ZERO));
        Sym::NonTerm(nt)
    }

    /// 零或多次：`A*` → 展开为 `_star → _star A | ε`
    /// 匹配时返回 `Block([item1, item2, ...])`，空匹配返回 `Block([])`。
    pub fn star(&mut self, syms: Vec<Sym>) -> Sym {
        let nt = self.fresh_nt("star");
        // 左递归：_star → _star syms
        let mut rec_rhs = vec![Sym::NonTerm(nt)];
        rec_rhs.extend(syms.clone());
        self.rule_with_builder(&format!("{}_rec", nt), nt, rec_rhs,
            |c| {
                let mut items = items_of(&c[0]);
                items.extend(c[1..].to_vec());
                ASTNode::Block(items, Span::ZERO)
            });
        // ε
        self.rule_with_builder(&format!("{}_eps", nt), nt, vec![eps()],
            |_| ASTNode::Block(Vec::new(), Span::ZERO));
        Sym::NonTerm(nt)
    }

    /// 一或多次：`A+` → 展开为 `_plus → _plus A | A`
    /// 匹配时返回 `Block([item1, item2, ...])`。
    pub fn plus(&mut self, syms: Vec<Sym>) -> Sym {
        let nt = self.fresh_nt("plus");
        // 左递归：_plus → _plus syms
        let mut rec_rhs = vec![Sym::NonTerm(nt)];
        rec_rhs.extend(syms.clone());
        self.rule_with_builder(&format!("{}_rec", nt), nt, rec_rhs,
            |c| {
                let mut items = items_of(&c[0]);
                items.extend(c[1..].to_vec());
                ASTNode::Block(items, Span::ZERO)
            });
        // 基础：_plus → syms
        self.rule_with_builder(&format!("{}_base", nt), nt, syms,
            |c| ASTNode::Block(c.to_vec(), Span::ZERO));
        Sym::NonTerm(nt)
    }

    /// 选择：`A | B | C` → 展开为同 LHS 多条产生式
    /// 返回中间非终结符。每个分支用默认 builder（单符号 → 透传，多符号 → Block）。
    pub fn choice(&mut self, alternatives: &[Vec<Sym>]) -> Sym {
        let nt = self.fresh_nt("choice");
        for (i, alt) in alternatives.iter().enumerate() {
            self.rule(&format!("{}_{}", nt, i), nt, alt.clone());
        }
        Sym::NonTerm(nt)
    }

    // ── 序列化：Grammar → Bright-EBNF 文本 ──

    /// 将语法序列化为 Bright-EBNF 文本（反向展开 _ebnf_* 中间非终结符）。
    /// 生成的文本不含 `=>` builder 子句；语法结构是完整的。
    pub fn to_ebnf(&self) -> String {
        let mut out = String::new();

        // 收集用户级规则（跳过 _ebnf_ 内部规则），按 LHS 分组并保持首次出现顺序
        let mut lhs_order: Vec<&&str> = Vec::new();
        let mut lhs_groups: std::collections::HashMap<&&str, Vec<&Rule>> = std::collections::HashMap::new();
        for rule in &self.rules {
            if rule.name.starts_with("_ebnf_") { continue; }
            let lhs: &&str = &rule.lhs;
            if !lhs_groups.contains_key(lhs) {
                lhs_order.push(lhs);
            }
            lhs_groups.entry(lhs).or_default().push(rule);
        }

        for lhs in &lhs_order {
            let rules = &lhs_groups[lhs];
            out.push_str(&format!("<{lhs}> = "));

            let alts: Vec<String> = rules.iter()
                .map(|r| self.rhs_to_ebnf(&r.rhs, false))
                .collect();
            out.push_str(&alts.join(" | "));
            out.push_str(";\n");
        }

        out
    }

    /// 将 RHS 符号序列转为 EBNF 字符串。
    /// `strip_self`：是否剥离对自身的引用（star/plus 递归规则）。
    fn rhs_to_ebnf(&self, rhs: &[Sym], strip_self: bool) -> String {
        let syms: Vec<String> = rhs.iter()
            .filter(|s| !strip_self || !matches!(s, Sym::NonTerm(_))) // star/plus 自引用被整个剥离
            .filter_map(|s| self.sym_to_ebnf(s))
            .collect();
        syms.join(", ")
    }

    /// 将单个 Sym 转为 EBNF 字符串。`_ebnf_*` 非终结符会被递归内联展开。
    fn sym_to_ebnf(&self, sym: &Sym) -> Option<String> {
        match sym {
            Sym::Exact { ty: TokenType::Keyword, lexeme } => Some(format!("\"{lexeme}\"")),
            Sym::Exact { ty: TokenType::Symbol, lexeme } => Some(format!("\"{lexeme}\"")),
            Sym::Exact { ty: TokenType::EndOfFile, .. } => Some("<EOF>".into()),
            Sym::Exact { lexeme, .. } => Some(format!("\"{lexeme}\"")),
            Sym::AnyOf(TokenType::Identifier) => Some("<Identifier>".into()),
            Sym::AnyOf(TokenType::Integral)    => Some("<Integral>".into()),
            Sym::AnyOf(TokenType::Decimal)     => Some("<Decimal>".into()),
            Sym::AnyOf(TokenType::String)      => Some("<String>".into()),
            Sym::AnyOf(TokenType::Char)        => Some("<Char>".into()),
            Sym::NonTerm(name) => {
                if name.starts_with("_ebnf_") {
                    self.expand_ebnf_nt(name)
                } else {
                    Some(format!("<{name}>"))
                }
            }
            Sym::Epsilon => Some("\"\"".into()),
            Sym::Except { inner, exclude } => {
                let inner_str = self.sym_to_ebnf(inner)?;
                let excluded: Vec<_> = exclude.iter().map(|s| format!("\"{s}\"")).collect();
                Some(format!("{inner_str} \\ {{{}}}", excluded.join(", ")))
            }
            _ => None,
        }
    }

    /// 解析 _ebnf_ 中间非终结符：根据后缀判断类型（opt/star/plus/choice）并展开。
    fn expand_ebnf_nt(&self, name: &str) -> Option<String> {
        let rules: Vec<&Rule> = self.rules.iter()
            .filter(|r| r.lhs == name)
            .collect();
        if rules.is_empty() { return None; }

        let classifier = name; // e.g., _ebnf_opt_3, _ebnf_star_0

        if classifier.contains("_opt_") {
            // 可选：取非 ε 的产生式 → 展开 → 包 (?)
            let content = rules.iter()
                .find(|r| !matches!(r.rhs.as_slice(), [Sym::Epsilon]))?;
            Some(format!("({})?", self.rhs_to_ebnf(&content.rhs, false)))

        } else if classifier.contains("_star_") {
            // 零或多次：取非 ε 的产生式，剥离自引用 → 展开 → 包 (*)
            let content = rules.iter()
                .find(|r| !matches!(r.rhs.as_slice(), [Sym::Epsilon]))?;
            // 自引用是第一个符号
            let stripped: Vec<&Sym> = content.rhs.iter()
                .filter(|s| !matches!(s, Sym::NonTerm(n) if *n == name))
                .collect();
            let inner: Vec<String> = stripped.iter()
                .filter_map(|s| self.sym_to_ebnf(s))
                .collect();
            Some(format!("({})*", inner.join(", ")))

        } else if classifier.contains("_plus_") {
            // 一或多次：取基础规则（无自引用）→ 展开 → 包 (+)
            let content = rules.iter()
                .find(|r| !r.rhs.iter().any(|s| matches!(s, Sym::NonTerm(n) if *n == name)))?;
            Some(format!("({})+", self.rhs_to_ebnf(&content.rhs, false)))

        } else if classifier.contains("_choice_") {
            // 选择：各条产生式分别展开 → 用 | 连接
            let alts: Vec<String> = rules.iter()
                .map(|r| self.rhs_to_ebnf(&r.rhs, false))
                .collect();
            if alts.len() == 1 {
                Some(alts.into_iter().next().unwrap())
            } else {
                Some(format!("({})", alts.join(" | ")))
            }

        } else {
            None
        }
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// Earley 项
// ══════════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone)]
struct Item {
    /// 产生式索引
    rule: usize,
    /// 圆点位置（0..=rhs.len()）
    dot: usize,
    /// 起始 token 位置
    origin: usize,
    /// 已归约完成的 RHS 子节点（每推进一次圆点就压入一个）
    children: Vec<ASTNode>,
}

impl Item {
    fn next_symbol<'a>(&self, grammar: &'a Grammar) -> Option<&'a Sym> {
        grammar.rules[self.rule].rhs.get(self.dot)
    }

    fn is_complete(&self, grammar: &Grammar) -> bool {
        self.dot >= grammar.rules[self.rule].rhs.len()
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// Earley 解析引擎
// ══════════════════════════════════════════════════════════════════════════════

pub struct EarleyParser<'a> {
    grammar: &'a Grammar,
    /// chart[i] = 在 token i 处的所有项
    chart: Vec<Vec<Item>>,
    /// (rule, dot, origin) 去重集 — O(1) 替代 O(n) 的 has_item 线性扫描
    added: Vec<HashSet<(usize, usize, usize)>>,
    /// 解析错误
    errors: Vec<Diagnostic>,
    /// Leo (1991) 优化 — 反向指针：
    /// waiting[pos][nt] = chart[pos] 中期待非终结符 nt 的项的下标列表
    /// 用于 complete() 时跳过 O(|chart|) 全扫描 → O(|期待 nt 的项|)
    /// 注：索引依赖 Vec::push 不使已有索引失效的保证
    waiting: Vec<HashMap<&'static str, Vec<usize>>>,
    /// Leo 确定性归约缓存：leo[j][A] = 唯一确定完成 A 的 (规则索引, 子节点)
    leo: Vec<HashMap<&'static str, (usize, Vec<ASTNode>)>>,
}

impl<'a> EarleyParser<'a> {
    pub fn new(grammar: &'a Grammar) -> Self {
        EarleyParser {
            grammar,
            chart: Vec::new(),
            added: Vec::new(),
            errors: Vec::new(),
            waiting: Vec::new(),
            leo: Vec::new(),
        }
    }

    // ──── 主解析入口 ────

    /// 解析 token 流，返回 (AST 根节点, 错误列表)
    /// 即使有错误，也尽可能继续解析并构建部分 AST；完全失败时返回空的 Program 节点
    /// 内部状态在每次调用前自动重置，可复用同一个 EarleyParser 实例
    pub fn parse(&mut self, tokens: &[Token]) -> (ASTNode, Vec<Diagnostic>) {
        // 重置内部缓冲区（复用已有分配）
        let n = tokens.len();
        self.chart.clear();
        self.chart.resize(n + 1, Vec::new());
        self.added.clear();
        self.added.resize(n + 1, HashSet::new());
        self.errors.clear();
        self.waiting.clear();
        self.waiting.resize(n + 1, HashMap::new());
        self.leo.clear();
        self.leo.resize(n + 1, HashMap::new());

        // 初始化：给起始符插入种子项
        for &rule_idx in self.grammar.rules_of(self.grammar.start_symbol()) {
            self.try_add_item(0, Item { rule: rule_idx, dot: 0, origin: 0, children: Vec::new() });
        }

        // 逐位置处理
        let mut pos = 0;
        while pos < self.chart.len() {
            self.process_chart_entry(pos);

            if pos < tokens.len() {
                let can_advance = self.try_scan(pos, tokens);
                if !can_advance {
                    pos = self.error_recovery(pos, tokens);
                    continue;
                }
            }
            pos += 1;
        }

        // 收集所有 origin 的完成 Program 项（错误恢复可能从头重新播种）
        // 不同 origin 之间插入 Error 节点标记断点
        let mut all_decls: Vec<ASTNode> = Vec::new();
        let mut last_origin: Option<usize> = None;
        for p in 0..=tokens.len() {
            for item in &self.chart[p] {
                if item.is_complete(self.grammar)
                    && self.grammar.rules[item.rule].lhs == self.grammar.start_symbol()
                {
                    // 新的 origin → 中间插 Error 断点（去重）
                    if let Some(prev) = last_origin {
                        if item.origin != prev
                            && !all_decls.is_empty()
                            && !matches!(all_decls.last(), Some(ASTNode::Error(_, _)))
                        {
                            all_decls.push(ASTNode::Error("解析错误".into(), Span::ZERO));
                        }
                    }
                    last_origin = Some(item.origin);

                    let node = self.grammar.build_ast(item.rule, &item.children);
                    match node {
                        ASTNode::Program(decls, _) => all_decls.extend(decls),
                        other => all_decls.push(other),
                    }
                }
            }
        }

        let root = if all_decls.is_empty() {
            ASTNode::Program(Vec::new(), Span::ZERO)
        } else {
            ASTNode::Program(all_decls, Span::ZERO)
        };

        (root, std::mem::take(&mut self.errors))
    }

    // ──── PREDICT + COMPLETE 循环 ────

    /// 处理 chart[pos] 中所有项的闭包（PREDICT + COMPLETE）。
    /// 核心优化：预提取 (rule, dot, origin) 值类型，只在需要 children 时才 clone，
    /// 避免了原有实现中每轮循环无条件 deep clone 整个 Item。
    fn process_chart_entry(&mut self, pos: usize) {
        let mut i = 0;
        while i < self.chart[pos].len() {
            // 预提取：值类型无需 clone，终结符路径（_ => {}）完全零开销
            let (rule, dot, origin) = {
                let item = &self.chart[pos][i];
                (item.rule, item.dot, item.origin)
            };

            match self.grammar.rules[rule].rhs.get(dot) {
                Some(Sym::NonTerm(nt)) => {
                    // PREDICT：children 为空，无需 clone
                    for &rule_idx in self.grammar.rules_of(nt) {
                        self.try_add_item(pos, Item {
                            rule: rule_idx, dot: 0, origin: pos, children: Vec::new(),
                        });
                    }
                    // ── nullable 优化：若 nt 可推导 ε → 直接跳过，不等 COMPLETE ──
                    if self.grammar.is_nullable(nt) {
                        if let Some(eps_rule) = self.grammar.find_epsilon_rule(nt) {
                            let ast = self.grammar.build_ast(eps_rule, &[]);
                            let mut nc = self.chart[pos][i].children.clone();
                            nc.push(ast);
                            self.try_add_item(pos, Item {
                                rule, dot: dot + 1, origin, children: nc,
                            });
                        }
                    }
                    // ── Leo 短路：nt 是此规则最后一个符号 且 已确定性完成 → 直接推进 ──
                    if self.grammar.is_last_in_rule(rule, nt) {
                        if let Some(&(completed_rule, ref children)) = self.leo[pos].get(nt) {
                            let ast = self.grammar.build_ast(completed_rule, children);
                            let mut nc = self.chart[pos][i].children.clone();
                            nc.push(ast);
                            self.try_add_item(pos, Item {
                                rule, dot: dot + 1, origin, children: nc,
                            });
                        }
                    }
                }
                Some(Sym::Epsilon) => {
                    // ε-产生式完成：需要 clone children
                    let completed = Item {
                        rule, dot: dot + 1, origin,
                        children: self.chart[pos][i].children.clone(),
                    };
                    self.complete(pos, &completed);
                }
                None => {
                    // 产生式完成：clone 整个 Item（complete 需要 &mut self 无法共享借用）
                    let completed = self.chart[pos][i].clone();
                    self.complete(pos, &completed);
                }
                _ => {} // 终结符：等待 SCAN 阶段，完全无开销
            }
            i += 1;
        }
    }

    // ──── COMPLETE ────

    fn complete(&mut self, pos: usize, completed: &Item) {
        let rule = &self.grammar.rules[completed.rule];
        let lhs = rule.lhs;
        let ast_node = self.grammar.build_ast(completed.rule, &completed.children);
        let origin = completed.origin;

        // ── Leo 记录：确定性归约缓存 ──
        self.record_leo(pos, lhs, completed.rule, &completed.children);

        // ── Leo 反向指针：O(|期待 lhs 的项|) 替代 O(|chart[origin]|) ──
        if let Some(indices) = self.waiting[origin].get(lhs) {
            // 复制索引值（usize 是 Copy 类型）释放 waiting 的借用，
            // 避免后续 add_item 时的借用冲突
            let indices: Vec<usize> = indices.iter().copied().collect();
            for idx in indices {
                let parent = &self.chart[origin][idx];
                if let Some(Sym::NonTerm(nt)) = parent.next_symbol(self.grammar) {
                    if *nt == lhs {
                        let mut new_children = parent.children.clone();
                        new_children.push(ast_node.clone());
                        let advanced = Item {
                            rule: parent.rule, dot: parent.dot + 1,
                            origin: parent.origin, children: new_children,
                        };
                        self.try_add_item(pos, advanced);
                    }
                }
            }
        }
    }

    /// Leo 确定性记录：用 Entry API 避免二次查找；
    /// 首次完成 nt → 插入缓存；再次完成（多条路径）→ 删除（标记为非确定性）
    fn record_leo(&mut self, pos: usize, nt: &'static str, rule_idx: usize, children: &[ASTNode]) {
        use std::collections::hash_map::Entry;
        match self.leo[pos].entry(nt) {
            Entry::Vacant(e) => { e.insert((rule_idx, children.to_vec())); }
            Entry::Occupied(e) => { e.remove(); }
        }
    }

    // ──── SCAN ────

    /// 扫描当前 token，推进所有圆点后是匹配终结符的项。
    /// 优化：先收集索引而非 clone Item，只在确定匹配时才 clone children。
    fn try_scan(&mut self, pos: usize, tokens: &[Token]) -> bool {
        let token = &tokens[pos];

        // 第一遍：收集匹配的索引（只检查终结符类型的符号）
        let mut matching: Vec<usize> = Vec::new();
        for (idx, item) in self.chart[pos].iter().enumerate() {
            if let Some(sym) = item.next_symbol(self.grammar) {
                if matches!(sym, Sym::Exact { .. } | Sym::AnyOf(_)) && sym.matches_token(token) {
                    matching.push(idx);
                }
            }
        }

        if matching.is_empty() {
            return false;
        }

        let leaf = token_to_ast_node(token);
        // 第二遍：通过索引访问，只 clone children
        for idx in matching {
            let item = &self.chart[pos][idx];
            let mut new_children = item.children.clone();
            new_children.push(leaf.clone());
            self.try_add_item(pos + 1, Item {
                rule: item.rule, dot: item.dot + 1,
                origin: item.origin, children: new_children,
            });
        }
        true
    }

    // ──── 错误恢复（panic mode）────

    /// 当前 token 无法解析时触发。
    /// 向前扫描找到下一个同步点（`;` `}` 或声明关键字），
    /// 注入合成 EOF 让已解析部分收尾，在同步点重新播种，返回新位置。
    fn error_recovery(&mut self, pos: usize, tokens: &[Token]) -> usize {
        let token = &tokens[pos];
        let expected: Vec<String> = self.collect_expected(pos);
        let expected_str = if expected.is_empty() {
            " <无>".to_string()
        } else if expected.len() <= 5 {
            expected.join("、")
        } else {
            let mut s: Vec<_> = expected.into_iter().take(5).collect();
            s.push("…".into());
            s.join("、")
        };

        // 向前找同步 token（语句边界 / 声明关键字）
        let sync_keywords: &[&str] = &[
            "$var", "$fn", "$struct", "$trait", "$module", "$impl", "$type",
            "$return", "$break", "$continue", "$defer", "$loop", "$if",
        ];
        let sync_syms: &[&str] = &[";", "}"];
        let mut sync_pos = pos;
        let mut skipped = 0;
        while sync_pos < tokens.len() {
            let is_sync = sync_syms.contains(&tokens[sync_pos].lexeme.as_str())
                || (tokens[sync_pos].token_type == TokenType::Keyword
                    && sync_keywords.contains(&tokens[sync_pos].lexeme.as_str()));
            if is_sync {
                break;
            }
            skipped += 1;
            sync_pos += 1;
        }

        let msg = if skipped > 0 {
            let sync_lex = if sync_pos < tokens.len() {
                format!("'{}'", tokens[sync_pos].lexeme)
            } else {
                "<EOF>".into()
            };
            format!(
                "此处预期 {}，实际得到 '{}'（跳过 {skipped} 个 token，在 {sync_lex} 处恢复）",
                expected_str, token.lexeme
            )
        } else {
            format!("此处预期 {}，实际得到 '{}'", expected_str, token.lexeme)
        };

        self.errors.push(Diagnostic::error(token.line, token.column, msg));

        // 注入合成 EOF，让已解析部分（origin=0）完成收尾
        // 同时检查当前位置和前一个位置——EOF 等待项可能被坏 token 卡在上一个 chart
        let mut eof_matching: Vec<(usize, usize)> = Vec::new();
        for p in [pos, pos.saturating_sub(1)] {
            for (idx, item) in self.chart[p].iter().enumerate() {
                if let Some(sym) = item.next_symbol(self.grammar) {
                    if matches!(sym, Sym::Exact { ty: TokenType::EndOfFile, .. }) {
                        eof_matching.push((p, idx));
                    }
                }
            }
        }
        for (p, idx) in eof_matching {
            let item = &self.chart[p][idx];
            let mut new_children = item.children.clone();
            new_children.push(ASTNode::Block(Vec::new(), Span::ZERO));
            self.try_add_item(pos + 1, Item {
                rule: item.rule, dot: item.dot + 1,
                origin: item.origin, children: new_children,
            });
        }

        // 在同步点重新播种
        // - sync_pos == pos 时需区分：
        //   · 终止符（}、;）→ 跳过，它不能启动新声明
        //   · 关键字（$fn、$var等）→ 原地重新播种，可被新声明消费
        // - 没找到同步 token → 至少前进一位
        let resume_pos = if sync_pos < tokens.len() {
            if sync_pos == pos && sync_syms.contains(&tokens[pos].lexeme.as_str()) {
                pos + 1
            } else {
                sync_pos
            }
        } else {
            pos + 1
        };
        if resume_pos <= tokens.len() {
            for &rule_idx in self.grammar.rules_of(self.grammar.start_symbol()) {
                self.try_add_item(resume_pos, Item {
                    rule: rule_idx, dot: 0, origin: resume_pos, children: Vec::new(),
                });
            }
        }

        resume_pos // 返回新位置，保证前进
    }

    fn collect_expected(&self, pos: usize) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for item in &self.chart[pos] {
            if let Some(name) = item.next_symbol(self.grammar).and_then(|s| s.terminal_name()) {
                if seen.insert(name.clone()) {
                    result.push(name);
                }
            }
        }
        result
    }

    // ──── 辅助方法 ────

    /// 添加 Earley 项到 chart[pos]，内置 O(1) 去重（HashSet）。
    /// 同时维护 waiting 反向指针表。
    fn try_add_item(&mut self, pos: usize, item: Item) {
        let key = (item.rule, item.dot, item.origin);
        if !self.added[pos].insert(key) {
            return; // 已存在，跳过
        }
        // Leo 反向指针：若圆点后是非终结符 → 记录到 waiting 表中
        if let Some(Sym::NonTerm(nt)) = item.next_symbol(self.grammar) {
            self.waiting[pos].entry(nt).or_default().push(self.chart[pos].len());
        }
        self.chart[pos].push(item);
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// Token → ASTNode 叶子转换
// ══════════════════════════════════════════════════════════════════════════════

/// 将 token 转换为对应的 ASTNode 叶子节点
/// 用于 SCAN 和错误恢复时，将消费的 token 存入 Item.children
pub fn token_to_ast_node(token: &Token) -> ASTNode {
    let span = Span::new(token.line as u32, token.column as u32);
    match token.token_type {
        TokenType::Integral => ASTNode::IntegerLiteral(token.lexeme.clone(), span),
        TokenType::Decimal => ASTNode::DecimalLiteral(token.lexeme.clone(), span),
        TokenType::String | TokenType::RawString => ASTNode::StringLiteral(token.lexeme.clone(), span),
        TokenType::Char => ASTNode::CharLiteral(token.lexeme.clone(), span),
        TokenType::Keyword | TokenType::Builtin | TokenType::Identifier => {
            ASTNode::Identifier(token.lexeme.clone(), span)
        }
        _ => ASTNode::Identifier(token.lexeme.clone(), span),
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// 符号构造辅助（语法糖）
// ══════════════════════════════════════════════════════════════════════════════

/// 精确匹配 Keyword（如 "$var"、"$fn"、"$$"）
pub fn kw(word: &'static str) -> Sym {
    assert!(
        crate::process::lexer::lexeme::KEYWORDS_LIST.is_contained(word),
        "kw(\"{word}\") — 该字符串未在 lexeme.rs 的 KEYWORDS 列表中注册"
    );
    Sym::Exact { ty: TokenType::Keyword, lexeme: word }
}

/// 精确匹配 Symbol（如 "("、"{"、";"）
pub fn sym(s: &'static str) -> Sym {
    assert!(
        crate::process::lexer::lexeme::SYMBOLS_LIST.is_contained(s),
        "sym(\"{s}\") — 该字符串未在 lexeme.rs 的 SYMBOLS 列表中注册"
    );
    Sym::Exact { ty: TokenType::Symbol, lexeme: s }
}

/// 精确匹配 Builtin（如 "Ptr"、"as"、"type_of"）
pub fn builtin(word: &'static str) -> Sym {
    assert!(
        crate::process::lexer::lexeme::BUILTINS_LIST.is_contained(word),
        "builtin(\"{word}\") — 该字符串未在 lexeme.rs 的 BUILTINS 列表中注册"
    );
    Sym::Exact { ty: TokenType::Builtin, lexeme: word }
}

/// 任意标识符
pub fn id() -> Sym { Sym::AnyOf(TokenType::Identifier) }

/// 任意整数
pub fn int() -> Sym { Sym::AnyOf(TokenType::Integral) }

/// 任意小数
pub fn dec() -> Sym { Sym::AnyOf(TokenType::Decimal) }

/// 任意字符串
pub fn str_lit() -> Sym { Sym::AnyOf(TokenType::String) }

/// 任意字符
pub fn char_lit() -> Sym { Sym::AnyOf(TokenType::Char) }

/// 非终结符引用
pub fn nt(name: &'static str) -> Sym { Sym::NonTerm(name) }

/// ε
pub fn eps() -> Sym { Sym::Epsilon }

/// EOF 终结符
pub fn eof() -> Sym { Sym::Exact { ty: TokenType::EndOfFile, lexeme: "" } }

// ══════════════════════════════════════════════════════════════════════════════
// 组合子辅助函数 — 从组合子生成的 AST 节点中提取数据
// ══════════════════════════════════════════════════════════════════════════════

/// 检查 `opt()` 是否匹配（内容非空）。
/// opt 不匹配时返回 `Block([])`，匹配时返回 `Block([...])`。
pub fn opt_matched(node: &ASTNode) -> bool {
    match node {
        ASTNode::Block(v, _) => !v.is_empty(),
        _ => true,
    }
}

/// 从 `opt()` 的 Block 结果中取第 `idx` 个元素。
/// 例如 `opt(vec![sym(":"), nt("Type")])` 中，`opt_at(&c[0], 1)` 得到 Type 节点。
pub fn opt_at(node: &ASTNode, idx: usize) -> Option<&ASTNode> {
    match node {
        ASTNode::Block(v, _) => v.get(idx),
        _ => if idx == 0 { Some(node) } else { None },
    }
}

/// 从 `star()` / `plus()` 的 Block 结果中提取元素列表。
pub fn items_of(node: &ASTNode) -> Vec<ASTNode> {
    match node {
        ASTNode::Block(v, _) | ASTNode::Program(v, _) => v.clone(),
        other => vec![other.clone()],
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// AST 构建辅助函数 — 供 ebnf! 宏生成的 builder 闭包引用
// ══════════════════════════════════════════════════════════════════════════════

/// 从 ASTNode 中提取标识符字符串
pub fn id_from_node(node: &ASTNode) -> String {
    match node {
        ASTNode::Identifier(s, _) => s.clone(),
        ASTNode::IntegerLiteral(s, _) | ASTNode::DecimalLiteral(s, _)
        | ASTNode::StringLiteral(s, _) | ASTNode::CharLiteral(s, _) => s.clone(),
        _ => format!("{:?}", node),
    }
}

/// 从 ASTNode 构造 Type
pub fn type_from_node(node: &ASTNode) -> Type {
    Type { name: id_from_node(node) }
}

/// 从 ASTNode 提取声明列表（Program 或 Block 的 Vec<ASTNode>），过滤空 Block
pub fn decls_from_node(node: &ASTNode) -> Vec<ASTNode> {
    match node {
        ASTNode::Program(v, _) | ASTNode::Block(v, _) => {
            v.iter()
                .filter(|n| !matches!(n, ASTNode::Block(b, _) if b.is_empty()))
                .cloned()
                .collect()
        }
        other => vec![other.clone()],
    }
}

/// 从 ASTNode 提取参数列表
pub fn params_from_node(node: &ASTNode) -> Vec<Param> {
    match node {
        // Param 规则将参数编码为 "name:type" 格式的 Identifier
        ASTNode::Identifier(s, _) => {
            if let Some(pos) = s.find(':') {
                vec![Param {
                    name: s[..pos].to_string(),
                    param_type: Type { name: s[pos + 1..].to_string() },
                }]
            } else {
                vec![Param { name: s.clone(), param_type: Type { name: String::new() } }]
            }
        }
        ASTNode::Block(v, _) | ASTNode::Program(v, _) => {
            v.iter().flat_map(|n| params_from_node(n)).collect()
        }
        _ => Vec::new(),
    }
}

/// 从 ASTNode 提取函数调用参数列表
pub fn args_from_node(node: &ASTNode) -> Vec<ASTNode> {
    match node {
        ASTNode::Block(v, _) | ASTNode::Program(v, _) => v.clone(),
        _ => Vec::new(),
    }
}



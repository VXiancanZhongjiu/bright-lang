// Crafting a Compiler -- BrightLang

use bright_compiler::process::compiler::compiler::Compiler;
use bright_compiler::process::parser::grammar::make_bright_grammar;
use bright_compiler::process::parser::parse;
use std::path::PathBuf;

fn main() {
    let root_path = PathBuf::from(file!()).parent().unwrap().to_path_buf();

    // ──── 从链式 API 生成 bright.ebnf ────
    let g = make_bright_grammar();
    let ebnf_text = g.to_ebnf();
    let ebnf_path = root_path.join("bright.ebnf");
    std::fs::write(&ebnf_path, &ebnf_text).expect("写入 bright.ebnf 失败");
    println!("已从 grammar.rs 生成 bright.ebnf ({} 条用户规则)", {
        let lines: Vec<&str> = ebnf_text.lines().filter(|l| !l.is_empty()).collect();
        lines.len()
    });
    println!("{}", "-".repeat(75));

    let main_path = root_path.join("Project").join("src").join("main.br");
    let mut compiler = Compiler::from_file(main_path.to_str().unwrap());
    compiler.traverse_output_tokens();
    println!("{}", "-".repeat(75));
    compiler.traverse_output_lexer_errors();
    println!("{}", "=".repeat(75));

    // ──── 语法分析：输出 AST 树 ────
    let tokens = compiler.all_tokens();
    let (ast, diagnostics) = parse(tokens);
    if !diagnostics.is_empty() {
        println!("=== 诊断信息 ===");
        for diag in &diagnostics {
            println!("{}", diag);
        }
        println!("{}", "-".repeat(75));
    }
    println!("=== AST 语法树 ===");
    println!("{}", ast.to_tree_string());

    println!("Program Ended!");
}

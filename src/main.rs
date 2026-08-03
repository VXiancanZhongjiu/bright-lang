// Crafting an Compiler -- BrightLang

use bright_compiler::process::compiler::compiler::Compiler;
use bright_compiler::process::parser::parse;
use std::path::PathBuf;

fn main() {
    let root_path = PathBuf::from(file!()).parent().unwrap().to_path_buf();

    let main_path = root_path.join("Project").join("src").join("main.br");
    let mut compiler = Compiler::from_file(main_path.to_str().unwrap());
    compiler.traverse_output_tokens();
    println!("{}", "-".repeat(75));
    compiler.traverse_output_lexer_errors();
    println!("{}", "-".repeat(75));

    // ──── 语法分析：输出 AST 树 ────
    let tokens = compiler.all_tokens();
    let (ast, parse_errors) = parse(tokens);
    if !parse_errors.is_empty() {
        println!("=== 解析错误 ===");
        for err in &parse_errors {
            println!("{}", err);
        }
        println!("{}", "-".repeat(75));
    }
    println!("=== AST 语法树 ===");
    println!("{}", ast.to_tree_string());

    println!("Program Ended!");
}

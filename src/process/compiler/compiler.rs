use crate::process::lexer::lexer::Lexer;
use crate::process::lexer::token::TokenType;

pub struct Compiler {
    lexer: Lexer,
}

impl Compiler {
    pub fn new() -> Self {
        Compiler {
            lexer: Lexer::new(),
        }
    }

    pub fn from_file(path: &str) -> Self {
        Compiler {
            lexer: Lexer::from_file(path),
        }
    }

    pub fn from_source(source: &str) -> Self {
        Compiler {
            lexer: Lexer::from_source(source),
        }
    }

    pub fn traverse_output_tokens(&self) {
        for token in self.lexer.all_tokens() {
            if token.token_type != TokenType::NewLine {
                println!("{}", token.to_format());
            }
        }
    }

    pub fn traverse_output_lexer_errors(&mut self) {
        self.lexer.check_all_errors();
        for error in self.lexer.errors() {
            println!("{}", error);
        }
    }

    pub fn all_tokens(&self) -> &Vec<crate::process::lexer::token::Token> {
        self.lexer.all_tokens()
    }
}

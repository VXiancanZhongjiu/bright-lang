use super::basic_lexer::{UseAction, UseActionType};
use super::token::{Token, TokenType};
use super::lexer::ErrorStorage;

// ──── 预处理器：在第一次词法分析后，处理 #include / #exclude 指令，产出位置感知的动作列表 ────
pub struct TokenRewriter<'a> {
    errors: &'a mut Vec<ErrorStorage>,
}

impl<'a> TokenRewriter<'a> {
    pub fn new(errors: &'a mut Vec<ErrorStorage>) -> Self {
        TokenRewriter { errors }
    }

    pub fn process(&mut self, tokens: &[Token]) -> Vec<UseAction> {
        let mut actions: Vec<UseAction> = Vec::new();
        let len = tokens.len();
        let mut i = 0;

        while i < len {
            let token = &tokens[i];
            if token.token_type != TokenType::MacroInstruction {
                i += 1;
                continue;
            }
            if !token.is_match("include", TokenType::MacroInstruction)
                && !token.is_match("exclude", TokenType::MacroInstruction)
            {
                i += 1;
                continue;
            }

            let is_include = token.is_match("include", TokenType::MacroInstruction);
            // 动作生效位置：取分号后第一个 token 的位置，若无则用当前 token 位置
            let mut action_pos = token.position;

            // 跳过 NewLine
            let mut j = i + 1;
            while j < len && tokens[j].token_type == TokenType::NewLine {
                j += 1;
            }

            if j >= len {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("'#{}' 后必须跟 '$内置名;' 或 'all_builtins;'", token.lexeme),
                ));
                i += 1;
                continue;
            }

            // #include all_builtins; / #exclude all_builtins;
            if tokens[j].is_match("all_builtins", TokenType::Identifier) {
                j += 1;
                while j < len && tokens[j].token_type == TokenType::NewLine {
                    j += 1;
                }
                if j >= len || !tokens[j].is_match(";", TokenType::Symbol) {
                    self.errors.push(ErrorStorage::new(
                        token.clone(),
                        format!("'#{} all_builtins' 后必须跟 ';'", token.lexeme),
                    ));
                    i = j;
                    continue;
                }
                // 动作在分号之后生效
                if j + 1 < len {
                    action_pos = tokens[j + 1].position;
                }
                actions.push(UseAction {
                    position: action_pos,
                    action_type: if is_include {
                        UseActionType::SetUseAll
                    } else {
                        UseActionType::ClearUseAll
                    },
                    name: String::new(),
                });
                i = j + 1;
                continue;
            }

            // #include $builtin; / #exclude $builtin;
            if !tokens[j].is_match("$", TokenType::Symbol) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("'#{}' 后必须跟 '$内置名;' 或 'all_builtins;'", token.lexeme),
                ));
                i += 1;
                continue;
            }

            j += 1;
            while j < len && tokens[j].token_type == TokenType::NewLine {
                j += 1;
            }
            if j >= len || tokens[j].token_type != TokenType::Builtin {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("'#{}' 后必须跟 '$内置名;'，但缺少内置名", token.lexeme),
                ));
                i = j;
                continue;
            }

            let builtin_name = tokens[j].lexeme.clone();

            j += 1;
            while j < len && tokens[j].token_type == TokenType::NewLine {
                j += 1;
            }
            if j >= len || !tokens[j].is_match(";", TokenType::Symbol) {
                self.errors.push(ErrorStorage::new(
                    token.clone(),
                    format!("'#{}' 后必须跟 '$内置名;'，但缺少 ';'", token.lexeme),
                ));
                i = j;
                continue;
            }
            // 动作在分号之后生效
            if j + 1 < len {
                action_pos = tokens[j + 1].position;
            }
            actions.push(UseAction {
                position: action_pos,
                action_type: if is_include {
                    UseActionType::AddToSet
                } else {
                    UseActionType::RemoveFromSet
                },
                name: builtin_name,
            });
            i = j + 1;
        }

        actions
    }
}

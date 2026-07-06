#![allow(dead_code)]
use crate::ast::*;
use crate::lexer::Token;
use std::collections::HashMap;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn consume(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        self.pos += 1;
        t
    }

    fn expect(&mut self, expected: Token) -> Result<(), String> {
        let t = self.consume();
        if t == expected {
            Ok(())
        } else {
            Err(format!("Expected {:?}, got {:?}", expected, t))
        }
    }

    pub fn parse_into(&mut self, bp: &mut SystemBlueprint) -> Result<(), String> {
        let mut defined_class: Option<String> = None;

        while self.peek() != &Token::Eof {
            match self.peek() {
                Token::KeywordDependency => {
                    let d = self.parse_dependency()?;
                    bp.dependencies.insert(d.name.clone(), d);
                }
                Token::KeywordClass => {
                    if defined_class.is_some() {
                        return Err(
                            "1つのファイルに複数のクラスを定義することはできません。".into()
                        );
                    }
                    let c = self.parse_class()?;
                    defined_class = Some(c.name.clone());
                    bp.classes.insert(c.name.clone(), c);
                }
                Token::KeywordState => {
                    let s = self.parse_state()?;
                    bp.states.insert(s.name.clone(), s);
                }
                t => {
                    return Err(format!(
                        "ファイル内に許可されていない定義があります: {:?}",
                        t
                    ));
                }
            }
        }

        if defined_class.is_none() {
            return Err("ファイル内にクラス定義が見つかりません。".into());
        }

        Ok(())
    }

    fn parse_dependency(&mut self) -> Result<DependencyDecl, String> {
        self.consume();
        let name = if let Token::Identifier(n) = self.consume() {
            n
        } else {
            return Err("Expected dependency name".into());
        };
        self.expect(Token::LBrace)?;

        let mut dep = DependencyDecl {
            name,
            requires: Vec::new(),
            require_parents: Vec::new(),
            require_children: Vec::new(),
        };

        while self.peek() != &Token::RBrace {
            match self.peek() {
                Token::KeywordRequires => {
                    self.consume();
                    let req_name = if let Token::Identifier(n) = self.consume() {
                        n
                    } else {
                        return Err("Expected component name".into());
                    };
                    self.expect(Token::Semicolon)?;
                    dep.requires.push(req_name);
                }
                Token::KeywordRequireParent => {
                    self.consume();
                    let req_name = if let Token::Identifier(n) = self.consume() {
                        n
                    } else {
                        return Err("Expected component name".into());
                    };
                    self.expect(Token::Semicolon)?;
                    dep.require_parents.push(req_name);
                }
                Token::KeywordRequireChild => {
                    self.consume();
                    let req_name = if let Token::Identifier(n) = self.consume() {
                        n
                    } else {
                        return Err("Expected component name".into());
                    };
                    self.expect(Token::Semicolon)?;
                    dep.require_children.push(req_name);
                }
                _ => {
                    return Err(format!(
                        "Unexpected token in dependency block: {:?}",
                        self.peek()
                    ))
                }
            }
        }
        self.expect(Token::RBrace)?;
        Ok(dep)
    }

    fn parse_type(&mut self) -> Result<TypeDecl, String> {
        let t = self.consume();
        let mut base_type = match t {
            Token::TypeInt => TypeDecl::Int,
            Token::TypeFloat => TypeDecl::Float,
            Token::TypeString => TypeDecl::String,
            Token::TypeBool => TypeDecl::Bool,
            Token::TypeDict => TypeDecl::Dict(Box::new(TypeDecl::String), Box::new(TypeDecl::String)),
            Token::KeywordVoid => TypeDecl::Void,
            Token::Identifier(n) => TypeDecl::Custom(n),
            _ => return Err(format!("無効な型が指定されました: {:?}", t)),
        };

        while self.peek() == &Token::LBracket {
            self.consume();
            self.expect(Token::RBracket)?;
            base_type = TypeDecl::Array(Box::new(base_type));
        }

        Ok(base_type)
    }

    fn parse_state(&mut self) -> Result<StateDecl, String> {
        self.consume();
        let name = if let Token::Identifier(n) = self.consume() {
            n
        } else {
            return Err("Expected state name".into());
        };
        self.expect(Token::LBrace)?;
        let mut items = HashMap::new();
        while self.peek() != &Token::RBrace {
            let mut is_default = false;
            let mut visibility = Visibility::Private;

            loop {
                match self.peek() {
                    Token::KeywordDefault => {
                        self.consume();
                        is_default = true;
                    }
                    Token::KeywordPublic => {
                        self.consume();
                        visibility = Visibility::Public;
                    }
                    Token::KeywordPrivate => {
                        self.consume();
                        visibility = Visibility::Private;
                    }
                    _ => break,
                }
            }

            let item_name = if let Token::Identifier(n) = self.consume() {
                n
            } else {
                return Err("Expected state item name".into());
            };

            let mut label = None;
            if self.peek() == &Token::LParen {
                self.consume();
                if let Token::StringLiteral(s) = self.consume() {
                    label = Some(s);
                } else {
                    return Err("Expected string literal for state label".into());
                }
                self.expect(Token::RParen)?;
            }

            let mut allowed_transitions = None;
            if self.peek() == &Token::Colon {
                self.consume();
                self.expect(Token::LBracket)?;

                let mut transitions = Vec::new();
                while self.peek() != &Token::RBracket {
                    if let Token::Identifier(target_state) = self.consume() {
                        transitions.push(target_state);

                        if self.peek() == &Token::Comma {
                            self.consume();
                        } else if self.peek() != &Token::RBracket {
                            return Err("Expected ',' or ']' in allowed transitions".into());
                        }
                    } else {
                        return Err("Expected state name in allowed transitions".into());
                    }
                }
                self.expect(Token::RBracket)?;
                allowed_transitions = Some(transitions);
            }

            self.expect(Token::LBrace)?;
            let mut bindings = HashMap::new();
            let mut assignments = Vec::new();

            while self.peek() != &Token::RBrace {
                let left_name = if let Token::Identifier(n) = self.consume() {
                    n
                } else {
                    return Err("Expected event name or variable name".into());
                };

                if self.peek() == &Token::LParen {
                    self.consume();
                    let mut args = Vec::new();
                    while self.peek() != &Token::RParen {
                        let arg_type = self.parse_type()?;
                        let arg_name = if let Token::Identifier(n) = self.consume() {
                            n
                        } else {
                            return Err("Expected argument name".into());
                        };
                        args.push((arg_type, arg_name));
                        if self.peek() == &Token::Comma {
                            self.consume();
                        }
                    }
                    self.expect(Token::RParen)?;
                    self.expect(Token::FatArrow)?;
                    
                    // 📌 修正: イベントボディを辞書ではなく `{ ... }` ブロックとしてパース
                    self.expect(Token::LBrace)?;
                    let mut statements = Vec::new();
                    while self.peek() != &Token::RBrace {
                        statements.push(self.parse_statement()?);
                    }
                    self.expect(Token::RBrace)?;

                    // ブロック終わりのセミコロン `;` を許容する
                    if self.peek() == &Token::Semicolon {
                        self.consume();
                    }

                    bindings.insert(
                        left_name.clone(),
                        StateBindingDecl {
                            event_name: left_name,
                            args,
                            statements, // Expression から Statements に変更
                        },
                    );
                } else if self.peek() == &Token::Equals {
                    self.consume();
                    let expr = self.parse_expression()?;
                    self.expect(Token::Semicolon)?;
                    assignments.push((left_name, expr));
                } else {
                    return Err("Expected '(' or '=' after identifier in state block".into());
                }
            }

            self.expect(Token::RBrace)?;
            items.insert(
                item_name.clone(),
                StateItemDecl {
                    name: item_name,
                    label,
                    visibility,
                    is_default,
                    allowed_transitions,
                    bindings,
                    assignments,
                },
            );
        }
        self.expect(Token::RBrace)?;
        Ok(StateDecl { name, items })
    }

    fn parse_class(&mut self) -> Result<ClassDecl, String> {
        self.consume();
        let name = if let Token::Identifier(n) = self.consume() {
            n
        } else {
            return Err("Class name".into());
        };
        self.expect(Token::LBrace)?;

        let mut cls = ClassDecl {
            name,
            fields: HashMap::new(),
            methods: HashMap::new(),
        };

        while self.peek() != &Token::RBrace {
            match self.peek() {
                Token::KeywordPublic | Token::KeywordPrivate | Token::KeywordFn => {
                    let visibility = match self.peek() {
                        Token::KeywordPublic => {
                            self.consume();
                            Visibility::Public
                        }
                        Token::KeywordPrivate => {
                            self.consume();
                            Visibility::Private
                        }
                        _ => Visibility::Private,
                    };
                    let method = self.parse_method(visibility)?;
                    cls.methods.insert(method.name.clone(), method);
                }
                _ => {
                    let mut is_const = false;
                    if self.peek() == &Token::KeywordConst {
                        self.consume();
                        is_const = true;
                    }
                    let type_decl = self.parse_type()?;
                    let fname = if let Token::Identifier(n) = self.consume() {
                        n
                    } else {
                        return Err("Field name".into());
                    };
                    let mut init_expr = None;
                    if self.peek() == &Token::Equals {
                        self.consume();
                        init_expr = Some(self.parse_expression()?);
                    }
                    self.expect(Token::Semicolon)?;
                    cls.fields.insert(
                        fname.clone(),
                        FieldDecl {
                            is_const,
                            name: fname,
                            type_decl,
                            init_expr,
                        },
                    );
                }
            }
        }

        self.expect(Token::RBrace)?;
        Ok(cls)
    }

    fn parse_method(&mut self, visibility: Visibility) -> Result<MethodDecl, String> {
        self.expect(Token::KeywordFn)?;
        let name = if let Token::Identifier(n) = self.consume() {
            n
        } else {
            return Err("Method name".into());
        };
        self.expect(Token::LParen)?;
        let mut args = Vec::new();
        while self.peek() != &Token::RParen {
            let arg_type = self.parse_type()?;
            let arg_name = if let Token::Identifier(n) = self.consume() {
                n
            } else {
                return Err("Expected argument name".into());
            };
            args.push((arg_type, arg_name));
            if self.peek() == &Token::Comma {
                self.consume();
            }
        }
        self.expect(Token::RParen)?;

        let ret_type = if self.peek() == &Token::Arrow {
            self.consume();
            self.parse_type()?
        } else {
            TypeDecl::Void
        };

        self.expect(Token::LBrace)?;
        let mut statements = Vec::new();
        while self.peek() != &Token::RBrace {
            statements.push(self.parse_statement()?);
        }
        self.expect(Token::RBrace)?;

        Ok(MethodDecl {
            visibility,
            name,
            ret_type,
            args,
            statements,
        })
    }

    fn parse_statement(&mut self) -> Result<Statement, String> {
        // 📌 追加: let による変数宣言のサポート (内部的に Assignment として扱う)
        if let Token::Identifier(n) = self.peek()
            && n == "let" {
                self.consume(); // "let" を消費
                let left = self.parse_expression()?; // 変数名を取得
                self.expect(Token::Equals)?;
                let right = self.parse_expression()?;
                self.expect(Token::Semicolon)?;
                return Ok(Statement::Assignment(left, right));
            }

        match self.peek() {
            Token::KeywordTry => {
                self.consume();
                self.expect(Token::LBrace)?;
                let mut try_stmts = Vec::new();
                while self.peek() != &Token::RBrace {
                    try_stmts.push(self.parse_statement()?);
                }
                self.expect(Token::RBrace)?;
                self.expect(Token::KeywordCatch)?;
                self.expect(Token::LParen)?;
                let catch_var = if let Token::Identifier(n) = self.consume() {
                    n
                } else {
                    return Err("Catch var".into());
                };
                self.expect(Token::RParen)?;
                self.expect(Token::LBrace)?;
                let mut catch_stmts = Vec::new();
                while self.peek() != &Token::RBrace {
                    catch_stmts.push(self.parse_statement()?);
                }
                self.expect(Token::RBrace)?;
                Ok(Statement::TryCatch(try_stmts, catch_var, catch_stmts))
            }
            Token::KeywordThrow => {
                self.consume();
                let expr = self.parse_expression()?;
                self.expect(Token::Semicolon)?;
                Ok(Statement::Throw(expr))
            }
            Token::KeywordReturn => {
                self.consume();
                if self.peek() == &Token::Semicolon {
                    self.consume();
                    Ok(Statement::ReturnVoid)
                } else {
                    let expr = self.parse_expression()?;
                    self.expect(Token::Semicolon)?;
                    Ok(Statement::Return(expr))
                }
            }
            Token::KeywordIf => {
                self.consume();
                self.expect(Token::LParen)?;
                let cond = self.parse_expression()?;
                self.expect(Token::RParen)?;
                self.expect(Token::LBrace)?;
                let mut then_stmts = Vec::new();
                while self.peek() != &Token::RBrace {
                    then_stmts.push(self.parse_statement()?);
                }
                self.expect(Token::RBrace)?;
                let mut else_stmts = Vec::new();
                if self.peek() == &Token::KeywordElse {
                    self.consume();
                    self.expect(Token::LBrace)?;
                    while self.peek() != &Token::RBrace {
                        else_stmts.push(self.parse_statement()?);
                    }
                    self.expect(Token::RBrace)?;
                }
                Ok(Statement::If(cond, then_stmts, else_stmts))
            }
            Token::KeywordSwitch => {
                self.consume();
                self.expect(Token::LParen)?;
                let cond = self.parse_expression()?;
                self.expect(Token::RParen)?;
                self.expect(Token::LBrace)?;
                let mut cases = Vec::new();
                while self.peek() != &Token::RBrace {
                    let case_expr = self.parse_expression()?;
                    self.expect(Token::FatArrow)?;
                    self.expect(Token::LBrace)?;
                    let mut stmts = Vec::new();
                    while self.peek() != &Token::RBrace {
                        stmts.push(self.parse_statement()?);
                    }
                    self.expect(Token::RBrace)?;
                    cases.push((case_expr, stmts));
                }
                self.expect(Token::RBrace)?;
                Ok(Statement::Switch(cond, cases))
            }
            Token::KeywordWhile => {
                self.consume();
                self.expect(Token::LParen)?;
                let cond = self.parse_expression()?;
                self.expect(Token::RParen)?;
                self.expect(Token::LBrace)?;
                let mut body = Vec::new();
                while self.peek() != &Token::RBrace {
                    body.push(self.parse_statement()?);
                }
                self.expect(Token::RBrace)?;
                Ok(Statement::While(cond, body))
            }
            Token::KeywordFor => {
                self.consume();
                self.expect(Token::LParen)?;
                let init = if self.peek() == &Token::Semicolon {
                    self.consume();
                    Statement::ExpressionStmt(Expression::LiteralNull)
                } else {
                    self.parse_statement()?
                };
                let cond = if self.peek() == &Token::Semicolon {
                    Expression::LiteralBool(true)
                } else {
                    self.parse_expression()?
                };
                self.expect(Token::Semicolon)?;
                let update = if self.peek() == &Token::RParen {
                    Statement::ExpressionStmt(Expression::LiteralNull)
                } else {
                    let expr = self.parse_expression()?;
                    if self.peek() == &Token::Equals {
                        self.consume();
                        Statement::Assignment(expr, self.parse_expression()?)
                    } else {
                        Statement::ExpressionStmt(expr)
                    }
                };
                self.expect(Token::RParen)?;
                self.expect(Token::LBrace)?;
                let mut body = Vec::new();
                while self.peek() != &Token::RBrace {
                    body.push(self.parse_statement()?);
                }
                self.expect(Token::RBrace)?;
                Ok(Statement::For(Box::new(init), cond, Box::new(update), body))
            }
            _ => {
                let expr = self.parse_expression()?;
                if self.peek() == &Token::Equals {
                    self.consume();
                    let right = self.parse_expression()?;
                    self.expect(Token::Semicolon)?;
                    Ok(Statement::Assignment(expr, right))
                } else {
                    self.expect(Token::Semicolon)?;
                    Ok(Statement::ExpressionStmt(expr))
                }
            }
        }
    }

    fn parse_access(&mut self) -> Result<Expression, String> {
        let mut left = self.parse_primary()?;
        loop {
            if self.peek() == &Token::Dot {
                self.consume();
                let prop = match self.consume() {
                    Token::Identifier(n) => n,
                    Token::KeywordState => "state".to_string(),
                    _ => return Err("Property".into()),
                };
                if self.peek() == &Token::LParen {
                    self.consume();
                    let mut args = Vec::new();
                    while self.peek() != &Token::RParen {
                        args.push(self.parse_expression()?);
                        if self.peek() == &Token::Comma {
                            self.consume();
                        }
                    }
                    self.expect(Token::RParen)?;
                    left = Expression::MethodCall(Box::new(left), prop, args);
                } else {
                    left = Expression::PropertyAccess(Box::new(left), prop);
                }
            } else if self.peek() == &Token::LBracket {
                self.consume();
                let index = self.parse_expression()?;
                self.expect(Token::RBracket)?;
                left = Expression::IndexAccess(Box::new(left), Box::new(index));
            } else if self.peek() == &Token::KeywordAs {
                self.consume();
                let t = self.parse_type()?;
                left = Expression::Cast(Box::new(left), t);
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_expression(&mut self) -> Result<Expression, String> {
        let mut left = self.parse_access()?;
        while matches!(
            self.peek(),
            Token::Plus
                | Token::Minus
                | Token::Star
                | Token::Slash
                | Token::LessThanEquals
                | Token::LessThan
                | Token::GreaterThan
                | Token::GreaterThanEquals
                | Token::EqualsEquals
                | Token::NotEquals
        ) {
            let op = match self.consume() {
                Token::Plus => "+",
                Token::Minus => "-",
                Token::Star => "*",
                Token::Slash => "/",
                Token::LessThanEquals => "<=",
                Token::LessThan => "<",
                Token::GreaterThan => ">",
                Token::GreaterThanEquals => ">=",
                Token::EqualsEquals => "==",
                Token::NotEquals => "!=",
                _ => "",
            };
            let right = self.parse_access()?;
            left = Expression::BinaryOp(Box::new(left), op.into(), Box::new(right));
        }
        Ok(left)
    }

    fn parse_interpolated_string(&mut self, s: &str) -> Result<Expression, String> {
        let mut parts = Vec::new();
        let mut current = String::new();
        let mut chars = s.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '$' && chars.peek() == Some(&'{') {
                chars.next();
                if !current.is_empty() {
                    parts.push(Expression::LiteralString(current.clone()));
                    current.clear();
                }
                let mut expr_str = String::new();
                while let Some(&ic) = chars.peek() {
                    if ic == '}' { break; }
                    expr_str.push(chars.next().unwrap());
                }
                chars.next(); 
                
                let mut mini_lexer = crate::lexer::Lexer::new(&expr_str);
                let mut mini_parser = Parser::new(mini_lexer.tokenize());
                parts.push(mini_parser.parse_expression()?);
            } else {
                current.push(c);
            }
        }
        if !current.is_empty() {
            parts.push(Expression::LiteralString(current));
        }

        if parts.is_empty() {
            return Ok(Expression::LiteralString(String::new()));
        }

        let mut expr = parts[0].clone();
        for part in parts.into_iter().skip(1) {
            expr = Expression::BinaryOp(Box::new(expr), "+".into(), Box::new(part));
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expression, String> {
        match self.peek() {
            Token::Identifier(n) => {
                let id = n.clone();
                self.consume();
                if self.peek() == &Token::LParen {
                    self.consume();
                    let mut args = Vec::new();
                    while self.peek() != &Token::RParen {
                        args.push(self.parse_expression()?);
                        if self.peek() == &Token::Comma {
                            self.consume();
                        }
                    }
                    self.expect(Token::RParen)?;
                    Ok(Expression::MethodCall(
                        Box::new(Expression::Identifier("global".into())),
                        id,
                        args,
                    ))
                } else {
                    Ok(Expression::Identifier(id))
                }
            }
            // 📌 追加: state キーワードを式（代入先など）で使えるように許可
            Token::KeywordState => {
                self.consume();
                Ok(Expression::Identifier("state".into()))
            }
            Token::IntLiteral(i) => {
                let v = *i;
                self.consume();
                Ok(Expression::LiteralInt(v))
            }
            Token::FloatLiteral(f) => {
                let v = *f;
                self.consume();
                Ok(Expression::LiteralFloat(v))
            }
            Token::StringLiteral(s) => {
                let v = s.clone();
                self.consume();
                if v.contains("${") {
                    return self.parse_interpolated_string(&v);
                }
                Ok(Expression::LiteralString(v))
            }
            Token::KeywordTrue => {
                self.consume();
                Ok(Expression::LiteralBool(true))
            }
            Token::KeywordFalse => {
                self.consume();
                Ok(Expression::LiteralBool(false))
            }
            Token::KeywordNull => {
                self.consume();
                Ok(Expression::LiteralNull)
            }
            Token::KeywordNew => {
                self.consume();
                let elem_type = self.parse_type()?;
                self.expect(Token::LBracket)?;
                let size_expr = self.parse_expression()?;
                self.expect(Token::RBracket)?;
                Ok(Expression::NewArray(elem_type, Box::new(size_expr)))
            }
            Token::LBracket => {
                self.consume();
                let mut elements = Vec::new();
                while self.peek() != &Token::RBracket {
                    elements.push(self.parse_expression()?);
                    if self.peek() == &Token::Comma {
                        self.consume();
                    }
                }
                self.expect(Token::RBracket)?;
                Ok(Expression::ArrayLiteral(elements))
            }
            Token::LBrace => {
                self.consume();
                let mut elements = Vec::new();
                while self.peek() != &Token::RBrace {
                    let key = self.parse_expression()?;
                    self.expect(Token::Colon)?;
                    let val = self.parse_expression()?;
                    elements.push((key, val));
                    if self.peek() == &Token::Comma {
                        self.consume();
                    }
                }
                self.expect(Token::RBrace)?;
                Ok(Expression::DictLiteral(elements))
            }
            Token::LParen => {
                self.consume();
                let expr = self.parse_expression()?;
                self.expect(Token::RParen)?;
                Ok(expr)
            }
            _ => Err(format!("Invalid expression: {:?}", self.peek())),
        }
    }
}
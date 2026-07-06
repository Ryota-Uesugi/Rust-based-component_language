#![allow(dead_code)]

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    KeywordModule,
    KeywordStruct,
    KeywordClass,
    KeywordDependency,
    KeywordPublic,
    KeywordPrivate,
    KeywordVoid,
    KeywordFn,
    KeywordTry,
    KeywordCatch,
    KeywordThrow,
    KeywordReturn,
    KeywordIf,
    KeywordElse,
    KeywordSwitch, // 📌 switch
    KeywordAs,     // 📌 as
    KeywordFor,
    KeywordWhile,
    KeywordNew,
    KeywordNull,
    TypeInt,
    TypeFloat,
    TypeString,
    TypeBool,
    TypeDict,
    KeywordTrue,
    KeywordFalse,
    KeywordRequires,
    KeywordRequireParent,
    KeywordRequireChild,
    KeywordState,
    KeywordDefault,
    KeywordConst,
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semicolon,
    Colon,
    Comma,
    Dot,
    Arrow,
    FatArrow, // 📌 =>
    Equals,
    LessThan,
    LessThanEquals,
    GreaterThan,
    GreaterThanEquals,
    EqualsEquals,
    NotEquals,
    Plus,
    Minus,
    Star,
    Slash,
    Identifier(String),
    IntLiteral(i32),
    FloatLiteral(f32),
    StringLiteral(String),
    Eof,
}

pub struct Lexer<'a> {
    input: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        let mut chars = input.chars().peekable();
        if chars.peek() == Some(&'\u{feff}') {
            chars.next();
        }
        Lexer { input: chars }
    }

    fn advance(&mut self) -> Option<char> {
        self.input.next()
    }

    fn peek(&mut self) -> Option<&char> {
        self.input.peek()
    }

    pub fn tokenize(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        while let Some(&c) = self.peek() {
            if c.is_whitespace() {
                self.advance();
            } else if c == '/' && self.input.clone().nth(1) == Some('/') {
                while let Some(&ch) = self.peek() {
                    if ch == '\n' {
                        break;
                    }
                    self.advance();
                }
            } else if c.is_alphabetic() || c == '_' {
                tokens.push(self.read_identifier_or_keyword());
            } else if c.is_ascii_digit() {
                tokens.push(self.read_number());
            } else if c == '"' {
                tokens.push(self.read_string());
            } else {
                tokens.push(self.read_symbol());
            }
        }
        tokens.push(Token::Eof);
        tokens
    }

    fn read_identifier_or_keyword(&mut self) -> Token {
        let mut word = String::new();
        while let Some(&c) = self.peek() {
            if c.is_alphanumeric() || c == '_' {
                word.push(self.advance().unwrap());
            } else {
                break;
            }
        }

        match word.as_str() {
            "module" => Token::KeywordModule,
            "struct" => Token::KeywordStruct,
            "class" => Token::KeywordClass,
            "dependency" => Token::KeywordDependency,
            "public" => Token::KeywordPublic,
            "private" => Token::KeywordPrivate,
            "void" => Token::KeywordVoid,
            "fn" => Token::KeywordFn,
            "try" => Token::KeywordTry,
            "catch" => Token::KeywordCatch,
            "throw" => Token::KeywordThrow,
            "return" => Token::KeywordReturn,
            "if" => Token::KeywordIf,
            "else" => Token::KeywordElse,
            "switch" => Token::KeywordSwitch,
            "as" => Token::KeywordAs,
            "for" => Token::KeywordFor,
            "while" => Token::KeywordWhile,
            "new" => Token::KeywordNew,
            "null" => Token::KeywordNull,
            "int" => Token::TypeInt,
            "float" => Token::TypeFloat,
            "string" => Token::TypeString,
            "bool" => Token::TypeBool,
            "dict" => Token::TypeDict,
            "true" => Token::KeywordTrue,
            "false" => Token::KeywordFalse,
            "requires" => Token::KeywordRequires,
            "require_parent" => Token::KeywordRequireParent,
            "require_child" => Token::KeywordRequireChild,
            "state" => Token::KeywordState,
            "default" => Token::KeywordDefault,
            "const" => Token::KeywordConst,
            _ => Token::Identifier(word),
        }
    }

    fn read_number(&mut self) -> Token {
        let mut n = String::new();
        let mut is_float = false;
        while let Some(&c) = self.peek() {
            if c.is_ascii_digit() {
                n.push(self.advance().unwrap());
            } else if c == '.' {
                let peek_next = self.input.clone().nth(1);
                if let Some(next_c) = peek_next {
                    if next_c.is_ascii_digit() {
                        n.push(self.advance().unwrap());
                        is_float = true;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if is_float {
            Token::FloatLiteral(n.parse().unwrap())
        } else {
            Token::IntLiteral(n.parse().unwrap())
        }
    }

    fn read_string(&mut self) -> Token {
        self.advance();
        let mut s = String::new();
        while let Some(&c) = self.peek() {
            if c == '"' {
                self.advance();
                break;
            }
            s.push(self.advance().unwrap());
        }
        Token::StringLiteral(s)
    }

    fn read_symbol(&mut self) -> Token {
        let c = self.advance().unwrap();
        match c {
            '{' => Token::LBrace,
            '}' => Token::RBrace,
            '(' => Token::LParen,
            ')' => Token::RParen,
            '[' => Token::LBracket,
            ']' => Token::RBracket,
            ';' => Token::Semicolon,
            ':' => Token::Colon,
            ',' => Token::Comma,
            '.' => Token::Dot,
            '=' => {
                if self.peek() == Some(&'>') {
                    self.advance();
                    Token::FatArrow
                } else if self.peek() == Some(&'=') {
                    self.advance();
                    Token::EqualsEquals
                } else {
                    Token::Equals
                }
            }
            // 📌 追加: != を処理
            '!' => {
                if self.peek() == Some(&'=') {
                    self.advance();
                    Token::NotEquals
                } else {
                    panic!("Unexpected symbol: !");
                }
            }
            // 📌 追加: > と >= を処理
            '>' => {
                if self.peek() == Some(&'=') {
                    self.advance();
                    Token::GreaterThanEquals
                } else {
                    Token::GreaterThan
                }
            }
            '+' => Token::Plus,
            '*' => Token::Star,
            '/' => Token::Slash,
            '-' => {
                if self.peek() == Some(&'>') {
                    self.advance();
                    Token::Arrow
                } else {
                    Token::Minus
                }
            }
            '<' => {
                if self.peek() == Some(&'=') {
                    self.advance();
                    Token::LessThanEquals
                } else {
                    Token::LessThan
                }
            }
            _ => panic!("Unexpected symbol: {}", c),
        }
    }
}

#![forbid(unsafe_code)]

//! Experimental Rust bootstrap compiler and bytecode runner for Otya `.ot`.
//!
//! This crate implements only the documented bootstrap subset. Its bytecode
//! verifier is structural validation, not a security sandbox.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    io::Write,
};

const BYTECODE_HEADER: &str = "OTBC 3";
const MAX_SOURCE_BYTES: usize = 1_048_576;
const MAX_BYTECODE_BYTES: usize = 1_048_576;
const MAX_INSTRUCTIONS: usize = 100_000;
const MAX_LOCAL_COUNT: u16 = 4_096;
const MAX_STACK_DEPTH: usize = 65_536;

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl Diagnostic {
    fn new(line: usize, column: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            message: message.into(),
        }
    }

    fn at(token: &Token, message: impl Into<String>) -> Self {
        Self::new(token.line, token.column, message)
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for Diagnostic {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Ident,
    Number,
    String,
    Module,
    Use,
    Fn,
    Let,
    Mut,
    Return,
    If,
    Else,
    While,
    True,
    False,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Colon,
    ColonColon,
    Semicolon,
    Comma,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Equal,
    EqualEqual,
    Bang,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    lexeme: String,
    line: usize,
    column: usize,
}

fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    let mut line = 1;
    let mut column = 1;

    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            if ch == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            index += 1;
            continue;
        }
        if ch == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
                column += 1;
            }
            continue;
        }

        let start_line = line;
        let start_column = column;
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = index;
            while index < chars.len()
                && (chars[index].is_ascii_alphanumeric() || chars[index] == '_')
            {
                index += 1;
                column += 1;
            }
            let text: String = chars[start..index].iter().collect();
            let kind = match text.as_str() {
                "module" => TokenKind::Module,
                "use" => TokenKind::Use,
                "fn" => TokenKind::Fn,
                "let" => TokenKind::Let,
                "mut" => TokenKind::Mut,
                "return" => TokenKind::Return,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                _ => TokenKind::Ident,
            };
            tokens.push(Token {
                kind,
                lexeme: text,
                line: start_line,
                column: start_column,
            });
            continue;
        }
        if ch.is_ascii_digit() {
            let start = index;
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
                column += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Number,
                lexeme: chars[start..index].iter().collect(),
                line: start_line,
                column: start_column,
            });
            continue;
        }
        if ch == '"' {
            index += 1;
            column += 1;
            let mut value = String::new();
            let mut closed = false;
            while index < chars.len() {
                let current = chars[index];
                if current == '"' {
                    index += 1;
                    column += 1;
                    closed = true;
                    break;
                }
                if current == '\n' {
                    return Err(Diagnostic::new(
                        line,
                        column,
                        "newline inside a string literal; use \\n instead",
                    ));
                }
                if current == '\\' {
                    index += 1;
                    column += 1;
                    let escaped = chars.get(index).copied().ok_or_else(|| {
                        Diagnostic::new(line, column, "unterminated escape sequence")
                    })?;
                    value.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        '\\' => '\\',
                        other => {
                            return Err(Diagnostic::new(
                                line,
                                column,
                                format!("unsupported escape sequence: \\{}", other),
                            ));
                        }
                    });
                    index += 1;
                    column += 1;
                    continue;
                }
                value.push(current);
                index += 1;
                column += 1;
            }
            if !closed {
                return Err(Diagnostic::new(
                    start_line,
                    start_column,
                    "unterminated string literal",
                ));
            }
            tokens.push(Token {
                kind: TokenKind::String,
                lexeme: value,
                line: start_line,
                column: start_column,
            });
            continue;
        }

        let (kind, width) = match ch {
            '(' => (TokenKind::LParen, 1),
            ')' => (TokenKind::RParen, 1),
            '{' => (TokenKind::LBrace, 1),
            '}' => (TokenKind::RBrace, 1),
            ';' => (TokenKind::Semicolon, 1),
            ',' => (TokenKind::Comma, 1),
            '+' => (TokenKind::Plus, 1),
            '-' if chars.get(index + 1) == Some(&'>') => (TokenKind::Arrow, 2),
            '-' => (TokenKind::Minus, 1),
            '*' => (TokenKind::Star, 1),
            '/' => (TokenKind::Slash, 1),
            '%' => (TokenKind::Percent, 1),
            ':' if chars.get(index + 1) == Some(&':') => (TokenKind::ColonColon, 2),
            ':' => (TokenKind::Colon, 1),
            '=' if chars.get(index + 1) == Some(&'=') => (TokenKind::EqualEqual, 2),
            '=' => (TokenKind::Equal, 1),
            '!' if chars.get(index + 1) == Some(&'=') => (TokenKind::BangEqual, 2),
            '!' => (TokenKind::Bang, 1),
            '<' if chars.get(index + 1) == Some(&'=') => (TokenKind::LessEqual, 2),
            '<' => (TokenKind::Less, 1),
            '>' if chars.get(index + 1) == Some(&'=') => (TokenKind::GreaterEqual, 2),
            '>' => (TokenKind::Greater, 1),
            _ => {
                return Err(Diagnostic::new(
                    line,
                    column,
                    format!("unexpected character: {}", ch),
                ));
            }
        };
        tokens.push(Token {
            kind,
            lexeme: chars[index..index + width].iter().collect(),
            line: start_line,
            column: start_column,
        });
        index += width;
        column += width;
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        lexeme: String::new(),
        line,
        column,
    });
    Ok(tokens)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Int,
    Text,
    Bool,
}

impl Type {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "I32" | "I64" | "Int" => Some(Self::Int),
            "Text" | "String" => Some(Self::Text),
            "Bool" => Some(Self::Bool),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
enum Expr {
    Int(i64),
    Text(String),
    Bool(bool),
    Name(String),
    Call {
        name: String,
        arguments: Vec<Expr>,
    },
    Unary(TokenKind, Box<Expr>),
    Binary(Box<Expr>, TokenKind, Box<Expr>),
}

#[derive(Debug, Clone)]
enum Statement {
    Let {
        name: String,
        mutable: bool,
        declared_type: Option<Type>,
        value: Expr,
    },
    Assign {
        name: String,
        value: Expr,
    },
    Print(Expr),
    Expression(Expr),
    Return(Option<Expr>),
    Call {
        name: String,
        arguments: Vec<Expr>,
    },
    If {
        condition: Expr,
        then_branch: Vec<Statement>,
        else_branch: Option<Vec<Statement>>,
    },
    While {
        condition: Expr,
        body: Vec<Statement>,
    },
}

#[derive(Debug, Clone)]
struct Parameter {
    name: String,
    ty: Type,
}

#[derive(Debug, Clone)]
struct FunctionAst {
    name: String,
    parameters: Vec<Parameter>,
    return_type: Option<Type>,
    body: Vec<Statement>,
}

#[derive(Debug, Clone)]
struct Program {
    functions: Vec<FunctionAst>,
}

struct Parser {
    tokens: Vec<Token>,
    current: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, current: 0 }
    }

    fn parse(mut self) -> Result<Program, Diagnostic> {
        while self.matches(TokenKind::Module) || self.matches(TokenKind::Use) {
            while !self.check(TokenKind::Semicolon) && !self.check(TokenKind::Eof) {
                self.advance();
            }
            self.consume(TokenKind::Semicolon, "expected ';' after declaration")?;
        }

        let mut functions = Vec::new();
        while !self.check(TokenKind::Eof) {
            self.consume(TokenKind::Fn, "expected a function declaration")?;
            let name = self
                .consume(TokenKind::Ident, "expected function name")?
                .lexeme
                .clone();
            self.consume(TokenKind::LParen, "expected '(' after function name")?;
            let mut parameters = Vec::new();
            if !self.check(TokenKind::RParen) {
                loop {
                    let parameter_name = self
                        .consume(TokenKind::Ident, "expected parameter name")?
                        .lexeme
                        .clone();
                    self.consume(
                        TokenKind::Colon,
                        "function parameters require an explicit type",
                    )?;
                    let type_token = self
                        .consume(TokenKind::Ident, "expected parameter type")?
                        .clone();
                    let ty = Type::from_name(&type_token.lexeme).ok_or_else(|| {
                        Diagnostic::at(
                            &type_token,
                            format!(
                                "unsupported parameter type '{}'; supported types are I32, I64, Text and Bool",
                                type_token.lexeme
                            ),
                        )
                    })?;
                    if parameters
                        .iter()
                        .any(|parameter: &Parameter| parameter.name == parameter_name)
                    {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!("duplicate parameter '{}'", parameter_name),
                        ));
                    }
                    parameters.push(Parameter {
                        name: parameter_name,
                        ty,
                    });
                    if !self.matches(TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.consume(TokenKind::RParen, "expected ')' after function parameters")?;


            let return_type = if self.matches(TokenKind::Arrow) {
                let return_token = self
                    .consume(TokenKind::Ident, "expected return type after '->'")?
                    .clone();
                if return_token.lexeme == "Unit" {
                    None
                } else {
                    Some(Type::from_name(&return_token.lexeme).ok_or_else(|| {
                        Diagnostic::at(
                            &return_token,
                            format!(
                                "unsupported return type '{}'; supported types are I32, I64, Text and Bool",
                                return_token.lexeme
                            ),
                        )
                    })?)
                }
            } else {
                None
            };
            if name == "main" && !parameters.is_empty() {
                return Err(Diagnostic::new(1, 1, "fn main() must not have parameters"));
            }
            if name == "main" && return_type.is_some() {
                return Err(Diagnostic::new(1, 1, "fn main() must return Unit"));
            }
            let body = self.block()?;
            functions.push(FunctionAst {
                name,
                parameters,
                return_type,
                body,
            });
        }

        if !functions.iter().any(|function| function.name == "main") {
            return Err(Diagnostic::new(
                1,
                1,
                "program requires a fn main() entry point",
            ));
        }
        Ok(Program { functions })
    }

    fn block(&mut self) -> Result<Vec<Statement>, Diagnostic> {
        self.consume(TokenKind::LBrace, "expected '{' to start function body")?;
        let mut statements = Vec::new();
        while !self.check(TokenKind::RBrace) && !self.check(TokenKind::Eof) {
            statements.push(self.statement()?);
        }
        self.consume(TokenKind::RBrace, "expected '}' to close function body")?;
        Ok(statements)
    }

    fn statement(&mut self) -> Result<Statement, Diagnostic> {
        if self.matches(TokenKind::If) {
            let condition = self.expression(0)?;
            let then_branch = self.block()?;
            let else_branch = if self.matches(TokenKind::Else) {
                Some(self.block()?)
            } else {
                None
            };
            return Ok(Statement::If {
                condition,
                then_branch,
                else_branch,
            });
        }
        if self.matches(TokenKind::While) {
            let condition = self.expression(0)?;
            let body = self.block()?;
            return Ok(Statement::While { condition, body });
        }
        if self.matches(TokenKind::Let) {
            let mutable = self.matches(TokenKind::Mut);
            let name = self
                .consume(TokenKind::Ident, "expected variable name")?
                .lexeme
                .clone();
            let declared_type = if self.matches(TokenKind::Colon) {
                let type_token = self
                    .consume(TokenKind::Ident, "expected a type name")?
                    .clone();
                Some(Type::from_name(&type_token.lexeme).ok_or_else(|| {
                    Diagnostic::at(
                        &type_token,
                        format!(
                            "unsupported type '{}'; supported types are I32, I64, Text and Bool",
                            type_token.lexeme
                        ),
                    )
                })?)
            } else {
                None
            };
            self.consume(TokenKind::Equal, "expected '=' in variable declaration")?;
            let value = self.expression(0)?;
            self.consume(
                TokenKind::Semicolon,
                "expected ';' after variable declaration",
            )?;
            return Ok(Statement::Let {
                name,
                mutable,
                declared_type,
                value,
            });
        }
        if self.matches(TokenKind::Return) {
            let value = if self.check(TokenKind::Semicolon) {
                None
            } else {
                Some(self.expression(0)?)
            };
            self.consume(TokenKind::Semicolon, "expected ';' after return")?;
            return Ok(Statement::Return(value));
        }
        if self.check(TokenKind::Ident) && self.peek_next().kind == TokenKind::Equal {
            let name = self.advance().lexeme.clone();
            self.advance();
            let value = self.expression(0)?;
            self.consume(TokenKind::Semicolon, "expected ';' after assignment")?;
            return Ok(Statement::Assign { name, value });
        }
        if self.check(TokenKind::Ident)
            && self.peek().lexeme == "io"
            && self.peek_next().kind == TokenKind::ColonColon
            && self.tokens.get(self.current + 2).map(|t| t.lexeme.as_str()) == Some("println")
        {
            self.advance();
            self.advance();
            self.advance();
            self.consume(TokenKind::LParen, "expected '(' after io::println")?;
            let value = self.expression(0)?;
            self.consume(TokenKind::RParen, "expected ')' after print value")?;
            self.consume(TokenKind::Semicolon, "expected ';' after print statement")?;
            return Ok(Statement::Print(value));
        }
        if self.check(TokenKind::Ident) && self.peek_next().kind == TokenKind::LParen {
            let name = self.advance().lexeme.clone();
            self.advance();
            let mut arguments = Vec::new();
            if !self.check(TokenKind::RParen) {
                loop {
                    arguments.push(self.expression(0)?);
                    if !self.matches(TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.consume(TokenKind::RParen, "expected ')' after function arguments")?;
            self.consume(TokenKind::Semicolon, "expected ';' after function call")?;
            return Ok(Statement::Call { name, arguments });
        }
        let expression = self.expression(0)?;
        self.consume(TokenKind::Semicolon, "expected ';' after expression")?;
        Ok(Statement::Expression(expression))
    }

    fn expression(&mut self, minimum_precedence: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.unary()?;
        loop {
            let (precedence, operator) = match self.peek().kind {
                TokenKind::EqualEqual => (1, TokenKind::EqualEqual),
                TokenKind::BangEqual => (1, TokenKind::BangEqual),
                TokenKind::Less => (1, TokenKind::Less),
                TokenKind::LessEqual => (1, TokenKind::LessEqual),
                TokenKind::Greater => (1, TokenKind::Greater),
                TokenKind::GreaterEqual => (1, TokenKind::GreaterEqual),
                TokenKind::Plus => (2, TokenKind::Plus),
                TokenKind::Minus => (2, TokenKind::Minus),
                TokenKind::Star => (3, TokenKind::Star),
                TokenKind::Slash => (3, TokenKind::Slash),
                TokenKind::Percent => (3, TokenKind::Percent),
                _ => break,
            };
            if precedence < minimum_precedence {
                break;
            }
            self.advance();
            let right = self.expression(precedence + 1)?;
            left = Expr::Binary(Box::new(left), operator, Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, Diagnostic> {
        if self.matches(TokenKind::Minus) {
            return Ok(Expr::Unary(TokenKind::Minus, Box::new(self.unary()?)));
        }
        if self.matches(TokenKind::Bang) {
            return Ok(Expr::Unary(TokenKind::Bang, Box::new(self.unary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Number => {
                let value = token.lexeme.parse::<i64>().map_err(|_| {
                    Diagnostic::at(
                        &token,
                        "integer literal is outside the supported 64-bit range",
                    )
                })?;
                Ok(Expr::Int(value))
            }
            TokenKind::String => Ok(Expr::Text(token.lexeme)),
            TokenKind::True => Ok(Expr::Bool(true)),
            TokenKind::False => Ok(Expr::Bool(false)),
            TokenKind::Ident if self.matches(TokenKind::LParen) => {
                let mut arguments = Vec::new();
                if !self.check(TokenKind::RParen) {
                    loop {
                        arguments.push(self.expression(0)?);
                        if !self.matches(TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.consume(TokenKind::RParen, "expected ')' after function arguments")?;
                Ok(Expr::Call {
                    name: token.lexeme,
                    arguments,
                })
            }
            TokenKind::Ident => Ok(Expr::Name(token.lexeme)),
            TokenKind::LParen => {
                let expression = self.expression(0)?;
                self.consume(TokenKind::RParen, "expected ')' after expression")?;
                Ok(expression)
            }
            _ => Err(Diagnostic::at(&token, "expected an expression")),
        }
    }

    fn matches(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn check(&self, kind: TokenKind) -> bool {
        self.peek().kind == kind
    }
    fn consume(&mut self, kind: TokenKind, message: &str) -> Result<&Token, Diagnostic> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(Diagnostic::at(self.peek(), message))
        }
    }
    fn advance(&mut self) -> &Token {
        let index = self.current;
        if self.current + 1 < self.tokens.len() {
            self.current += 1;
        }
        &self.tokens[index]
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.current]
    }
    fn peek_next(&self) -> &Token {
        self.tokens
            .get(self.current + 1)
            .unwrap_or_else(|| self.tokens.last().expect("lexer always adds EOF"))
    }
}

#[derive(Debug, Clone, Copy)]
struct Variable {
    slot: u16,
    ty: Type,
    mutable: bool,
}

#[derive(Debug, Clone)]
enum Instruction {
    PushInt(i64),
    PushText(String),
    PushBool(bool),
    Load(u16),
    Store(u16),
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Negate,
    Not,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Print,
    Pop,
    JumpIfFalse(usize),
    Jump(usize),
    Call(usize),
    Return,
    Halt,
}

#[derive(Debug, Clone)]
struct FunctionInfo {
    name: String,
    entry: usize,
    end: usize,
    local_count: u16,
    parameter_types: Vec<Type>,
    return_type: Option<Type>,
}

#[derive(Debug, Clone)]
pub struct Bytecode {
    functions: Vec<FunctionInfo>,
    instructions: Vec<Instruction>,
}

struct Compiler {
    scopes: Vec<HashMap<String, Variable>>,
    next_slot: u16,
    instructions: Vec<Instruction>,
    function_signatures: HashMap<String, (usize, Vec<Type>, Option<Type>)>,
    return_type: Option<Type>,
}

impl Compiler {
    fn new(
        function_signatures: HashMap<String, (usize, Vec<Type>, Option<Type>)>,
        return_type: Option<Type>,
    ) -> Self {
        Self {
            scopes: vec![HashMap::new()],
            next_slot: 0,
            instructions: Vec::new(),
            function_signatures,
            return_type,
        }
    }

    fn compile(program: Program) -> Result<Bytecode, Diagnostic> {
        let mut names = HashMap::new();
        for (index, function) in program.functions.iter().enumerate() {
            if names.insert(function.name.clone(), index).is_some() {
                return Err(Diagnostic::new(
                    1,
                    1,
                    format!("function '{}' is declared more than once", function.name),
                ));
            }
        }
        let main_index = *names
            .get("main")
            .ok_or_else(|| Diagnostic::new(1, 1, "program requires a fn main() entry point"))?;
        if !program.functions[main_index].parameters.is_empty() {
            return Err(Diagnostic::new(1, 1, "fn main() must not have parameters"));
        }

        let signatures: HashMap<String, (usize, Vec<Type>, Option<Type>)> = program
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                (
                    function.name.clone(),
                    (
                        index,
                        function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.ty)
                            .collect(),
                        function.return_type,
                    ),
                )
            })
            .collect();

        let mut instructions = Vec::new();
        let mut functions = Vec::new();
        for function in &program.functions {
            let mut compiler = Compiler::new(signatures.clone(), function.return_type);
            for parameter in &function.parameters {
                if compiler.next_slot >= MAX_LOCAL_COUNT {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        "function exceeds the bootstrap local-variable limit",
                    ));
                }
                let slot = compiler.next_slot;
                compiler.next_slot += 1;
                compiler.scopes[0].insert(
                    parameter.name.clone(),
                    Variable {
                        slot,
                        ty: parameter.ty,
                        mutable: false,
                    },
                );
            }

            let entry = instructions.len();
            let returned = compiler.compile_statements(&function.body)?;
            if function.return_type.is_some() && !returned {
                return Err(Diagnostic::new(
                    1,
                    1,
                    format!(
                        "function '{}' must return {:?} on every reachable path",
                        function.name, function.return_type
                    ),
                ));
            }
            if !returned {
                compiler.instructions.push(if function.name == "main" {
                    Instruction::Halt
                } else {
                    Instruction::Return
                });
            }
            if compiler.next_slot > MAX_LOCAL_COUNT {
                return Err(Diagnostic::new(
                    1,
                    1,
                    "function exceeds the bootstrap local-variable limit",
                ));
            }
            for instruction in &mut compiler.instructions {
                match instruction {
                    Instruction::JumpIfFalse(target) | Instruction::Jump(target) => {
                        *target += entry;
                    }
                    _ => {}
                }
            }
            let end = entry + compiler.instructions.len();
            functions.push(FunctionInfo {
                name: function.name.clone(),
                entry,
                end,
                local_count: compiler.next_slot,
                parameter_types: function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.ty)
                    .collect(),
                return_type: function.return_type,
            });
            instructions.extend(compiler.instructions);
            if instructions.len() > MAX_INSTRUCTIONS {
                return Err(Diagnostic::new(
                    1,
                    1,
                    "program exceeds the bootstrap instruction limit",
                ));
            }
        }

        let bytecode = Bytecode {
            functions,
            instructions,
        };
        bytecode.verify().map_err(|error| {
            Diagnostic::new(
                1,
                1,
                format!("compiler emitted invalid bootstrap bytecode: {error}"),
            )
        })?;
        Ok(bytecode)
    }

    fn compile_statements(&mut self, statements: &[Statement]) -> Result<bool, Diagnostic> {
        for statement in statements {
            if self.statement(statement)? {
                return Ok(true);
            }
            if self.instructions.len() > MAX_INSTRUCTIONS {
                return Err(Diagnostic::new(
                    1,
                    1,
                    "function exceeds the bootstrap instruction limit",
                ));
            }
        }
        Ok(false)
    }

    fn compile_scoped_block(&mut self, statements: &[Statement]) -> Result<bool, Diagnostic> {
        self.scopes.push(HashMap::new());
        let result = self.compile_statements(statements);
        self.scopes.pop();
        result
    }

    fn resolve_variable(&self, name: &str) -> Option<&Variable> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn statement(&mut self, statement: &Statement) -> Result<bool, Diagnostic> {
        match statement {
            Statement::Let {
                name,
                mutable,
                declared_type,
                value,
            } => {
                if self
                    .scopes
                    .last()
                    .expect("root scope exists")
                    .contains_key(name)
                {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        format!("variable '{}' is already declared in this scope", name),
                    ));
                }
                let actual_type = self.expression(value)?;
                if let Some(expected) = declared_type {
                    if *expected != actual_type {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!(
                                "variable '{}' expects {:?}, but its value has type {:?}",
                                name, expected, actual_type
                            ),
                        ));
                    }
                }
                let slot = self.next_slot;
                self.next_slot = self
                    .next_slot
                    .checked_add(1)
                    .ok_or_else(|| Diagnostic::new(1, 1, "too many local variables"))?;
                self.scopes.last_mut().expect("root scope exists").insert(
                    name.clone(),
                    Variable {
                        slot,
                        ty: actual_type,
                        mutable: *mutable,
                    },
                );
                self.instructions.push(Instruction::Store(slot));
                Ok(false)
            }
            Statement::Assign { name, value } => {
                let variable = *self
                    .resolve_variable(name)
                    .ok_or_else(|| Diagnostic::new(1, 1, format!("unknown variable '{}'", name)))?;
                if !variable.mutable {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        format!(
                            "cannot assign to immutable variable '{}'; declare it with 'let mut'",
                            name
                        ),
                    ));
                }
                let actual_type = self.expression(value)?;
                if variable.ty != actual_type {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        format!(
                            "assignment to '{}' expects {:?}, but received {:?}",
                            name, variable.ty, actual_type
                        ),
                    ));
                }
                self.instructions.push(Instruction::Store(variable.slot));
                Ok(false)
            }
            Statement::Print(value) => {
                self.expression(value)?;
                self.instructions.push(Instruction::Print);
                Ok(false)
            }
            Statement::Call { name, arguments } => {
                let (function_index, expected_types, return_type) =
                    self.function_signatures.get(name).cloned().ok_or_else(|| {
                        Diagnostic::new(1, 1, format!("unknown function '{}'", name))
                    })?;
                if name == "main" {
                    return Err(Diagnostic::new(1, 1, "fn main() cannot be called directly"));
                }
                if arguments.len() != expected_types.len() {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        format!(
                            "function '{}' expects {} argument(s), received {}",
                            name,
                            expected_types.len(),
                            arguments.len()
                        ),
                    ));
                }
                for (argument, expected_type) in arguments.iter().zip(expected_types.iter()) {
                    let actual_type = self.expression(argument)?;
                    if actual_type != *expected_type {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!(
                                "function '{}' expects argument type {:?}, received {:?}",
                                name, expected_type, actual_type
                            ),
                        ));
                    }
                }
                self.instructions.push(Instruction::Call(function_index));
                if return_type.is_some() {
                    self.instructions.push(Instruction::Pop);
                }
                Ok(false)
            }
            Statement::Expression(value) => {
                self.expression(value)?;
                self.instructions.push(Instruction::Pop);
                Ok(false)
            }
            Statement::Return(value) => {
                match (self.return_type, value) {
                    (None, None) => {}
                    (None, Some(_)) => {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            "Unit functions cannot return a value",
                        ));
                    }
                    (Some(expected), Some(expression)) => {
                        let actual = self.expression(expression)?;
                        if actual != expected {
                            return Err(Diagnostic::new(
                                1,
                                1,
                                format!(
                                    "return expects {:?}, but received {:?}",
                                    expected, actual
                                ),
                            ));
                        }
                    }
                    (Some(expected), None) => {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!("function must return a value of type {:?}", expected),
                        ));
                    }
                }
                self.instructions.push(Instruction::Return);
                Ok(true)
            }
            Statement::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let condition_type = self.expression(condition)?;
                if condition_type != Type::Bool {
                    return Err(Diagnostic::new(1, 1, "if condition must be a Bool"));
                }
                let branch_instruction = self.instructions.len();
                self.instructions.push(Instruction::JumpIfFalse(usize::MAX));
                let then_returns = self.compile_scoped_block(then_branch)?;
                match else_branch {
                    Some(else_statements) => {
                        let end_jump = if then_returns {
                            None
                        } else {
                            let index = self.instructions.len();
                            self.instructions.push(Instruction::Jump(usize::MAX));
                            Some(index)
                        };
                        let else_start = self.instructions.len();
                        self.instructions[branch_instruction] =
                            Instruction::JumpIfFalse(else_start);
                        let else_returns = self.compile_scoped_block(else_statements)?;
                        let end = self.instructions.len();
                        if let Some(index) = end_jump {
                            self.instructions[index] = Instruction::Jump(end);
                        }
                        Ok(then_returns && else_returns)
                    }
                    None => {
                        let end = self.instructions.len();
                        self.instructions[branch_instruction] = Instruction::JumpIfFalse(end);
                        Ok(false)
                    }
                }
            }
            Statement::While { condition, body } => {
                let loop_start = self.instructions.len();
                let condition_type = self.expression(condition)?;
                if condition_type != Type::Bool {
                    return Err(Diagnostic::new(1, 1, "while condition must be a Bool"));
                }
                let exit_jump = self.instructions.len();
                self.instructions.push(Instruction::JumpIfFalse(usize::MAX));
                let body_returns = self.compile_scoped_block(body)?;
                if !body_returns {
                    self.instructions.push(Instruction::Jump(loop_start));
                }
                let end = self.instructions.len();
                self.instructions[exit_jump] = Instruction::JumpIfFalse(end);
                Ok(false)
            }
        }
    }

    fn expression(&mut self, expression: &Expr) -> Result<Type, Diagnostic> {
        match expression {
            Expr::Int(value) => {
                self.instructions.push(Instruction::PushInt(*value));
                Ok(Type::Int)
            }
            Expr::Text(value) => {
                self.instructions.push(Instruction::PushText(value.clone()));
                Ok(Type::Text)
            }
            Expr::Bool(value) => {
                self.instructions.push(Instruction::PushBool(*value));
                Ok(Type::Bool)
            }
            Expr::Name(name) => {
                let variable = *self
                    .resolve_variable(name)
                    .ok_or_else(|| Diagnostic::new(1, 1, format!("unknown variable '{}'", name)))?;
                self.instructions.push(Instruction::Load(variable.slot));
                Ok(variable.ty)
            }
            Expr::Call { name, arguments } => {
                let (function_index, expected_types, return_type) =
                    self.function_signatures.get(name).cloned().ok_or_else(|| {
                        Diagnostic::new(1, 1, format!("unknown function '{}'", name))
                    })?;
                if name == "main" {
                    return Err(Diagnostic::new(1, 1, "fn main() cannot be called directly"));
                }
                let result_type = return_type.ok_or_else(|| {
                    Diagnostic::new(
                        1,
                        1,
                        format!("Unit function '{}' cannot be used as a value", name),
                    )
                })?;
                if arguments.len() != expected_types.len() {
                    return Err(Diagnostic::new(
                        1,
                        1,
                        format!(
                            "function '{}' expects {} argument(s), received {}",
                            name,
                            expected_types.len(),
                            arguments.len()
                        ),
                    ));
                }
                for (argument, expected_type) in arguments.iter().zip(expected_types.iter()) {
                    let actual_type = self.expression(argument)?;
                    if actual_type != *expected_type {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!(
                                "function '{}' expects argument type {:?}, received {:?}",
                                name, expected_type, actual_type
                            ),
                        ));
                    }
                }
                self.instructions.push(Instruction::Call(function_index));
                Ok(result_type)
            }
            Expr::Unary(operator, value) => {
                let ty = self.expression(value)?;
                match operator {
                    TokenKind::Minus if ty == Type::Int => {
                        self.instructions.push(Instruction::Negate);
                        Ok(Type::Int)
                    }
                    TokenKind::Bang if ty == Type::Bool => {
                        self.instructions.push(Instruction::Not);
                        Ok(Type::Bool)
                    }
                    TokenKind::Minus => Err(Diagnostic::new(1, 1, "unary '-' requires an integer")),
                    TokenKind::Bang => Err(Diagnostic::new(1, 1, "unary '!' requires a boolean")),
                    _ => Err(Diagnostic::new(1, 1, "unsupported unary operator")),
                }
            }
            Expr::Binary(left, operator, right) => {
                let left_type = self.expression(left)?;
                let right_type = self.expression(right)?;
                let instruction = match operator {
                    TokenKind::Plus if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Add
                    }
                    TokenKind::Minus if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Subtract
                    }
                    TokenKind::Star if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Multiply
                    }
                    TokenKind::Slash if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Divide
                    }
                    TokenKind::Percent if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Remainder
                    }
                    TokenKind::EqualEqual if left_type == right_type => Instruction::Equal,
                    TokenKind::BangEqual if left_type == right_type => Instruction::NotEqual,
                    TokenKind::Less if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Less
                    }
                    TokenKind::LessEqual if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::LessEqual
                    }
                    TokenKind::Greater if left_type == Type::Int && right_type == Type::Int => {
                        Instruction::Greater
                    }
                    TokenKind::GreaterEqual
                        if left_type == Type::Int && right_type == Type::Int =>
                    {
                        Instruction::GreaterEqual
                    }
                    _ => {
                        return Err(Diagnostic::new(
                            1,
                            1,
                            format!(
                                "operator '{}' does not support operands {:?} and {:?}",
                                operator_name(*operator),
                                left_type,
                                right_type
                            ),
                        ));
                    }
                };
                let result_type = match operator {
                    TokenKind::EqualEqual
                    | TokenKind::BangEqual
                    | TokenKind::Less
                    | TokenKind::LessEqual
                    | TokenKind::Greater
                    | TokenKind::GreaterEqual => Type::Bool,
                    _ => Type::Int,
                };
                self.instructions.push(instruction);
                Ok(result_type)
            }
        }
    }
}

fn operator_name(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::Slash => "/",
        TokenKind::Percent => "%",
        TokenKind::EqualEqual => "==",
        TokenKind::BangEqual => "!=",
        TokenKind::Less => "<",
        TokenKind::LessEqual => "<=",
        TokenKind::Greater => ">",
        TokenKind::GreaterEqual => ">=",
        _ => "?",
    }
}

pub fn compile_source(source: &str) -> Result<Bytecode, Diagnostic> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Diagnostic::new(
            1,
            1,
            "source file exceeds the 1 MiB bootstrap limit",
        ));
    }
    let bytecode = Compiler::compile(Parser::new(lex(source)?).parse()?)?;
    bytecode.verify().map_err(|error| {
        Diagnostic::new(
            1,
            1,
            format!("compiler emitted invalid bootstrap bytecode: {error}"),
        )
    })?;
    Ok(bytecode)
}

fn verify_stack(depth: &mut usize, needed: usize, instruction: usize) -> Result<(), String> {
    if *depth < needed {
        return Err(format!(
            "bytecode stack underflow at instruction {}: needs {}, has {}",
            instruction, needed, *depth
        ));
    }
    *depth -= needed;
    Ok(())
}

impl Bytecode {
    pub fn verify(&self) -> Result<(), String> {
        if self.functions.is_empty() || self.functions.len() > 4_096 {
            return Err(
                "bytecode function table is empty or exceeds the runtime limit".to_string(),
            );
        }
        let instruction_count = self.instructions.len();
        if instruction_count == 0 || instruction_count > MAX_INSTRUCTIONS {
            return Err(
                "bytecode instruction count is empty or exceeds the runtime limit".to_string(),
            );
        }
        let main_count = self
            .functions
            .iter()
            .filter(|function| function.name == "main")
            .count();
        if main_count != 1 {
            return Err("bytecode must contain exactly one main function".to_string());
        }

        let mut names = std::collections::HashSet::new();
        let mut ranges: Vec<(usize, usize)> = self
            .functions
            .iter()
            .map(|function| (function.entry, function.end))
            .collect();
        ranges.sort_unstable();
        let mut next_entry = 0usize;
        for (entry, end) in ranges {
            if entry != next_entry {
                return Err("function instruction ranges overlap or leave gaps".to_string());
            }
            next_entry = end;
        }
        if next_entry != instruction_count {
            return Err("function instruction ranges do not cover all bytecode".to_string());
        }

        for function in &self.functions {
            if !names.insert(function.name.as_str()) {
                return Err(format!("duplicate function '{}'", function.name));
            }
            if function.entry >= function.end || function.end > instruction_count {
                return Err(format!(
                    "function '{}' has invalid instruction bounds",
                    function.name
                ));
            }
            if function.local_count > MAX_LOCAL_COUNT
                || function.parameter_types.len() > function.local_count as usize
            {
                return Err(format!(
                    "function '{}' has invalid local/parameter count",
                    function.name
                ));
            }
            if function.name == "main" && !function.parameter_types.is_empty() {
                return Err("main function must not have parameters".to_string());
            }

            let mut depths = vec![None; function.end - function.entry];
            let mut queue = VecDeque::new();
            depths[0] = Some(0usize);
            queue.push_back(function.entry);
            let mut has_terminal = false;

            while let Some(index) = queue.pop_front() {
                if index < function.entry || index >= function.end {
                    return Err(format!(
                        "control flow escaped function '{}' at instruction {}",
                        function.name, index
                    ));
                }
                let local_index = index - function.entry;
                let mut depth =
                    depths[local_index].expect("queued instructions have a stack depth");
                let mut successors = Vec::with_capacity(2);
                match &self.instructions[index] {
                    Instruction::PushInt(_)
                    | Instruction::PushText(_)
                    | Instruction::PushBool(_) => {
                        depth += 1;
                        successors.push(index + 1);
                    }
                    Instruction::Load(slot) => {
                        if *slot >= function.local_count {
                            return Err(format!(
                                "LOAD at instruction {} references invalid local slot {}",
                                index, slot
                            ));
                        }
                        depth += 1;
                        successors.push(index + 1);
                    }
                    Instruction::Store(slot) => {
                        if *slot >= function.local_count {
                            return Err(format!(
                                "STORE at instruction {} references invalid local slot {}",
                                index, slot
                            ));
                        }
                        verify_stack(&mut depth, 1, index)?;
                        successors.push(index + 1);
                    }
                    Instruction::Add
                    | Instruction::Subtract
                    | Instruction::Multiply
                    | Instruction::Divide
                    | Instruction::Remainder
                    | Instruction::Equal
                    | Instruction::NotEqual
                    | Instruction::Less
                    | Instruction::LessEqual
                    | Instruction::Greater
                    | Instruction::GreaterEqual => {
                        verify_stack(&mut depth, 2, index)?;
                        depth += 1;
                        successors.push(index + 1);
                    }
                    Instruction::Negate | Instruction::Not => {
                        verify_stack(&mut depth, 1, index)?;
                        depth += 1;
                        successors.push(index + 1);
                    }
                    Instruction::Print | Instruction::Pop => {
                        verify_stack(&mut depth, 1, index)?;
                        successors.push(index + 1);
                    }
                    Instruction::JumpIfFalse(target) => {
                        verify_stack(&mut depth, 1, index)?;
                        successors.push(*target);
                        successors.push(index + 1);
                    }
                    Instruction::Jump(target) => successors.push(*target),
                    Instruction::Call(target) => {
                        let called = self.functions.get(*target).ok_or_else(|| {
                            format!(
                                "CALL at instruction {} references unknown function {}",
                                index, target
                            )
                        })?;
                        if called.name == "main" {
                            return Err("CALL cannot target main".to_string());
                        }
                        verify_stack(&mut depth, called.parameter_types.len(), index)?;
                        if called.return_type.is_some() {
                            depth += 1;
                        }
                        successors.push(index + 1);
                    }
                    Instruction::Return => {
                        let expected_depth = if function.return_type.is_some() { 1 } else { 0 };
                        if depth != expected_depth {
                            return Err(format!(
                                "RETURN in function '{}' requires {} stack value(s), found {}",
                                function.name, expected_depth, depth
                            ));
                        }
                        has_terminal = true;
                    }
                    Instruction::Halt => {
                        if function.name != "main" || function.return_type.is_some() {
                            return Err("HALT is only valid in Unit main".to_string());
                        }
                        if depth != 0 {
                            return Err(format!(
                                "terminal instruction {} leaves {} value(s) on the stack",
                                index, depth
                            ));
                        }
                        has_terminal = true;
                    }
                }

                if depth > MAX_STACK_DEPTH {
                    return Err(format!(
                        "bytecode stack exceeds the runtime limit at instruction {}",
                        index
                    ));
                }

                for successor in successors {
                    if successor < function.entry || successor >= function.end {
                        return Err(format!(
                            "control flow from instruction {} targets invalid instruction {}",
                            index, successor
                        ));
                    }
                    let next = successor - function.entry;
                    match depths[next] {
                        Some(existing) if existing != depth => {
                            return Err(format!(
                                "inconsistent stack depth at instruction {}: {} and {}",
                                successor, existing, depth
                            ));
                        }
                        Some(_) => {}
                        None => {
                            depths[next] = Some(depth);
                            queue.push_back(successor);
                        }
                    }
                }
            }

            if !has_terminal {
                return Err(format!(
                    "function '{}' has no reachable RETURN or HALT",
                    function.name
                ));
            }
            if depths.iter().any(Option::is_none) {
                return Err(format!(
                    "function '{}' contains unreachable instructions",
                    function.name
                ));
            }
        }
        Ok(())
    }

    pub fn serialize(&self) -> String {
        let mut output = format!("{}\nFUNCTIONS {}\n", BYTECODE_HEADER, self.functions.len());
        for function in &self.functions {
            let parameter_types: String = function
                .parameter_types
                .iter()
                .map(|ty| match ty {
                    Type::Int => 'I',
                    Type::Text => 'T',
                    Type::Bool => 'B',
                })
                .collect();
            let return_type = match function.return_type {
                None => 'U',
                Some(Type::Int) => 'I',
                Some(Type::Text) => 'T',
                Some(Type::Bool) => 'B',
            };
            output.push_str(&format!(
                "FUNCTION {} {} {} {} {} {}\n",
                encode_hex(function.name.as_bytes()),
                function.entry,
                function.end,
                function.local_count,
                if parameter_types.is_empty() { "-" } else { &parameter_types },
                return_type
            ));
        }
        output.push_str("INSTRUCTIONS\n");
        for instruction in &self.instructions {
            let line = match instruction {
                Instruction::PushInt(value) => format!("PUSH_INT {}", value),
                Instruction::PushText(value) => {
                    format!("PUSH_TEXT {}", encode_hex(value.as_bytes()))
                }
                Instruction::PushBool(value) => format!("PUSH_BOOL {}", if *value { 1 } else { 0 }),
                Instruction::Load(value) => format!("LOAD {}", value),
                Instruction::Store(value) => format!("STORE {}", value),
                Instruction::Add => "ADD".to_string(),
                Instruction::Subtract => "SUB".to_string(),
                Instruction::Multiply => "MUL".to_string(),
                Instruction::Divide => "DIV".to_string(),
                Instruction::Remainder => "REM".to_string(),
                Instruction::Negate => "NEG".to_string(),
                Instruction::Not => "NOT".to_string(),
                Instruction::Equal => "EQ".to_string(),
                Instruction::NotEqual => "NE".to_string(),
                Instruction::Less => "LT".to_string(),
                Instruction::LessEqual => "LE".to_string(),
                Instruction::Greater => "GT".to_string(),
                Instruction::GreaterEqual => "GE".to_string(),
                Instruction::Print => "PRINT".to_string(),
                Instruction::Pop => "POP".to_string(),
                Instruction::JumpIfFalse(target) => format!("JUMP_IF_FALSE {}", target),
                Instruction::Jump(target) => format!("JUMP {}", target),
                Instruction::Call(target) => format!("CALL {}", target),
                Instruction::Return => "RETURN".to_string(),
                Instruction::Halt => "HALT".to_string(),
            };
            output.push_str(&line);
            output.push('\n');
        }
        output
    }

    pub fn deserialize(source: &str) -> Result<Self, String> {
        if source.len() > MAX_BYTECODE_BYTES {
            return Err("bytecode artifact exceeds the 1 MiB runtime limit".to_string());
        }
        let mut lines = source.lines();
        if lines.next() != Some(BYTECODE_HEADER) {
            return Err("invalid bytecode header; expected OTBC 3".to_string());
        }
        let function_count = lines
            .next()
            .and_then(|line| line.strip_prefix("FUNCTIONS "))
            .ok_or_else(|| "missing FUNCTIONS header".to_string())?
            .parse::<usize>()
            .map_err(|_| "invalid function count".to_string())?;
        if function_count == 0 || function_count > 4_096 {
            return Err(
                "bytecode function count is empty or exceeds the runtime limit".to_string(),
            );
        }

        let mut functions = Vec::with_capacity(function_count);
        for index in 0..function_count {
            let line = lines
                .next()
                .ok_or_else(|| "truncated function table".to_string())?;
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 7 || parts[0] != "FUNCTION" {
                return Err(format!("invalid function metadata at line {}", index + 3));
            }
            let name = String::from_utf8(decode_hex(parts[1])?)
                .map_err(|_| format!("function name at line {} is not UTF-8", index + 3))?;
            let entry = parts[2]
                .parse::<usize>()
                .map_err(|_| "invalid function entry".to_string())?;
            let end = parts[3]
                .parse::<usize>()
                .map_err(|_| "invalid function end".to_string())?;
            let local_count = parts[4]
                .parse::<u16>()
                .map_err(|_| "invalid function local count".to_string())?;
            let parameter_types = if parts[5] == "-" {
                Vec::new()
            } else {
                parts[5]
                    .chars()
                    .map(|value| match value {
                        'I' => Ok(Type::Int),
                        'T' => Ok(Type::Text),
                        'B' => Ok(Type::Bool),
                        _ => Err("unknown parameter type in function metadata".to_string()),
                    })
                    .collect::<Result<Vec<_>, _>>()?
            };
            let return_type = match parts[6] {
                "U" => None,
                "I" => Some(Type::Int),
                "T" => Some(Type::Text),
                "B" => Some(Type::Bool),
                _ => return Err("unknown return type in function metadata".to_string()),
            };
            functions.push(FunctionInfo {
                name,
                entry,
                end,
                local_count,
                parameter_types,
                return_type,
            });
        }
        if lines.next() != Some("INSTRUCTIONS") {
            return Err("missing INSTRUCTIONS marker".to_string());
        }

        let mut instructions = Vec::new();
        for (index, line) in lines.enumerate() {
            let parts: Vec<&str> = line.splitn(2, ' ').collect();
            let opcode = parts[0];
            let argument = parts.get(1).copied().unwrap_or("");
            let bytecode_line = index + function_count + 4;
            let instruction = match opcode {
                "PUSH_INT" => {
                    Instruction::PushInt(argument.parse().map_err(|_| {
                        format!("invalid integer at bytecode line {}", bytecode_line)
                    })?)
                }
                "PUSH_TEXT" => Instruction::PushText(
                    String::from_utf8(decode_hex(argument).map_err(|error| {
                        format!("invalid text at bytecode line {}: {}", bytecode_line, error)
                    })?)
                    .map_err(|_| format!("text at bytecode line {} is not UTF-8", bytecode_line))?,
                ),
                "PUSH_BOOL" => match argument {
                    "0" => Instruction::PushBool(false),
                    "1" => Instruction::PushBool(true),
                    _ => {
                        return Err(format!(
                            "invalid boolean at bytecode line {}",
                            bytecode_line
                        ));
                    }
                },
                "LOAD" => Instruction::Load(
                    argument
                        .parse()
                        .map_err(|_| format!("invalid LOAD at bytecode line {}", bytecode_line))?,
                ),
                "STORE" => Instruction::Store(
                    argument
                        .parse()
                        .map_err(|_| format!("invalid STORE at bytecode line {}", bytecode_line))?,
                ),
                "ADD" => Instruction::Add,
                "SUB" => Instruction::Subtract,
                "MUL" => Instruction::Multiply,
                "DIV" => Instruction::Divide,
                "REM" => Instruction::Remainder,
                "NEG" => Instruction::Negate,
                "NOT" => Instruction::Not,
                "EQ" => Instruction::Equal,
                "NE" => Instruction::NotEqual,
                "LT" => Instruction::Less,
                "LE" => Instruction::LessEqual,
                "GT" => Instruction::Greater,
                "GE" => Instruction::GreaterEqual,
                "PRINT" => Instruction::Print,
                "POP" => Instruction::Pop,
                "JUMP_IF_FALSE" => Instruction::JumpIfFalse(argument.parse().map_err(|_| {
                    format!("invalid JUMP_IF_FALSE at bytecode line {}", bytecode_line)
                })?),
                "JUMP" => Instruction::Jump(
                    argument
                        .parse()
                        .map_err(|_| format!("invalid JUMP at bytecode line {}", bytecode_line))?,
                ),
                "CALL" => Instruction::Call(
                    argument
                        .parse()
                        .map_err(|_| format!("invalid CALL at bytecode line {}", bytecode_line))?,
                ),
                "RETURN" => Instruction::Return,
                "HALT" => Instruction::Halt,
                _ => {
                    return Err(format!(
                        "unknown opcode '{}' at bytecode line {}",
                        opcode, bytecode_line
                    ));
                }
            };
            instructions.push(instruction);
            if instructions.len() > MAX_INSTRUCTIONS {
                return Err("bytecode instruction count exceeds the runtime limit".to_string());
            }
        }
        let bytecode = Self {
            functions,
            instructions,
        };
        bytecode.verify()?;
        Ok(bytecode)
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
    let mut pairs = value.as_bytes().chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return Err("hex text must have an even number of characters".to_string());
    }
    let mut output = Vec::with_capacity(pairs.len());
    for pair in &mut pairs {
        let high = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| "non-hexadecimal character".to_string())?;
        let low = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| "non-hexadecimal character".to_string())?;
        output.push(((high << 4) | low) as u8);
    }
    Ok(output)
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Int(i64),
    Text(String),
    Bool(bool),
}

impl Value {
    fn matches_type(&self, ty: Type) -> bool {
        matches!(
            (self, ty),
            (Value::Int(_), Type::Int)
                | (Value::Text(_), Type::Text)
                | (Value::Bool(_), Type::Bool)
        )
    }
}

fn pop_value(stack: &mut Vec<Value>) -> Result<Value, String> {
    stack
        .pop()
        .ok_or_else(|| "runtime stack underflow".to_string())
}
fn pop_int(stack: &mut Vec<Value>) -> Result<i64, String> {
    match pop_value(stack)? {
        Value::Int(value) => Ok(value),
        _ => Err("runtime type mismatch: expected integer".to_string()),
    }
}

const MAX_CALL_DEPTH: usize = 1_024;

struct CallFrame {
    function_index: usize,
    instruction_pointer: usize,
    locals: Vec<Option<Value>>,
}

pub fn execute<W: Write>(bytecode: &Bytecode, output: &mut W) -> Result<(), String> {
    bytecode.verify()?;
    let main_index = bytecode
        .functions
        .iter()
        .position(|function| function.name == "main")
        .ok_or_else(|| "bytecode is missing main".to_string())?;
    let main = &bytecode.functions[main_index];
    let mut frames = vec![CallFrame {
        function_index: main_index,
        instruction_pointer: main.entry,
        locals: vec![None; main.local_count as usize],
    }];
    let mut stack: Vec<Value> = Vec::new();

    while !frames.is_empty() {
        let (function_index, instruction_index) = {
            let frame = frames.last_mut().expect("call stack is non-empty");
            let function = &bytecode.functions[frame.function_index];
            if frame.instruction_pointer < function.entry
                || frame.instruction_pointer >= function.end
            {
                return Err(format!(
                    "instruction pointer escaped function '{}'",
                    function.name
                ));
            }
            let index = frame.instruction_pointer;
            frame.instruction_pointer += 1;
            (frame.function_index, index)
        };
        let instruction = bytecode.instructions[instruction_index].clone();
        match instruction {
            Instruction::PushInt(value) => stack.push(Value::Int(value)),
            Instruction::PushText(value) => stack.push(Value::Text(value)),
            Instruction::PushBool(value) => stack.push(Value::Bool(value)),
            Instruction::Load(slot) => {
                let frame = frames.last().expect("active frame exists");
                let value = frame
                    .locals
                    .get(slot as usize)
                    .and_then(Option::as_ref)
                    .cloned()
                    .ok_or_else(|| {
                        format!("read of uninitialized or invalid local slot {}", slot)
                    })?;
                stack.push(value);
            }
            Instruction::Store(slot) => {
                let value = pop_value(&mut stack)?;
                let frame = frames.last_mut().expect("active frame exists");
                let destination = frame
                    .locals
                    .get_mut(slot as usize)
                    .ok_or_else(|| format!("invalid local slot {}", slot))?;
                *destination = Some(value);
            }
            Instruction::Add => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                stack.push(Value::Int(
                    left.checked_add(right)
                        .ok_or_else(|| "integer overflow in '+'".to_string())?,
                ));
            }
            Instruction::Subtract => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                stack.push(Value::Int(
                    left.checked_sub(right)
                        .ok_or_else(|| "integer overflow in '-'".to_string())?,
                ));
            }
            Instruction::Multiply => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                stack.push(Value::Int(
                    left.checked_mul(right)
                        .ok_or_else(|| "integer overflow in '*'".to_string())?,
                ));
            }
            Instruction::Divide => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                let result = left.checked_div(right).ok_or_else(|| {
                    if right == 0 {
                        "division by zero".to_string()
                    } else {
                        "integer overflow in '/'".to_string()
                    }
                })?;
                stack.push(Value::Int(result));
            }
            Instruction::Remainder => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                let result = left.checked_rem(right).ok_or_else(|| {
                    if right == 0 {
                        "remainder by zero".to_string()
                    } else {
                        "integer overflow in '%'".to_string()
                    }
                })?;
                stack.push(Value::Int(result));
            }
            Instruction::Negate => {
                let value = pop_int(&mut stack)?;
                stack.push(Value::Int(
                    value
                        .checked_neg()
                        .ok_or_else(|| "integer overflow in unary '-'".to_string())?,
                ));
            }
            Instruction::Not => match pop_value(&mut stack)? {
                Value::Bool(value) => stack.push(Value::Bool(!value)),
                _ => return Err("runtime type mismatch: expected boolean".to_string()),
            },
            Instruction::Equal | Instruction::NotEqual => {
                let right = pop_value(&mut stack)?;
                let left = pop_value(&mut stack)?;
                let equal = left == right;
                stack.push(Value::Bool(if matches!(instruction, Instruction::Equal) {
                    equal
                } else {
                    !equal
                }));
            }
            Instruction::Less
            | Instruction::LessEqual
            | Instruction::Greater
            | Instruction::GreaterEqual => {
                let right = pop_int(&mut stack)?;
                let left = pop_int(&mut stack)?;
                let result = match instruction {
                    Instruction::Less => left < right,
                    Instruction::LessEqual => left <= right,
                    Instruction::Greater => left > right,
                    Instruction::GreaterEqual => left >= right,
                    _ => unreachable!(),
                };
                stack.push(Value::Bool(result));
            }
            Instruction::Print => {
                match pop_value(&mut stack)? {
                    Value::Int(value) => writeln!(output, "{}", value),
                    Value::Text(value) => writeln!(output, "{}", value),
                    Value::Bool(value) => writeln!(output, "{}", value),
                }
                .map_err(|error| format!("output error: {}", error))?;
            }
            Instruction::Pop => {
                pop_value(&mut stack)?;
            }
            Instruction::JumpIfFalse(target) => match pop_value(&mut stack)? {
                Value::Bool(false) => {
                    frames
                        .last_mut()
                        .expect("active frame exists")
                        .instruction_pointer = target;
                }
                Value::Bool(true) => {}
                _ => {
                    return Err(
                        "runtime type mismatch: branch condition must be boolean".to_string()
                    );
                }
            },
            Instruction::Jump(target) => {
                frames
                    .last_mut()
                    .expect("active frame exists")
                    .instruction_pointer = target;
            }
            Instruction::Call(target) => {
                if frames.len() >= MAX_CALL_DEPTH {
                    return Err("maximum function call depth exceeded".to_string());
                }
                let callee = &bytecode.functions[target];
                let mut arguments = Vec::with_capacity(callee.parameter_types.len());
                for _ in 0..callee.parameter_types.len() {
                    arguments.push(pop_value(&mut stack)?);
                }
                arguments.reverse();
                for (index, (value, expected_type)) in
                    arguments.iter().zip(callee.parameter_types.iter()).enumerate()
                {
                    if !value.matches_type(*expected_type) {
                        return Err(format!(
                            "runtime argument {} for function '{}' has the wrong type",
                            index + 1,
                            callee.name
                        ));
                    }
                }
                let mut locals = vec![None; callee.local_count as usize];
                for (slot, value) in arguments.into_iter().enumerate() {
                    locals[slot] = Some(value);
                }
                frames.push(CallFrame {
                    function_index: target,
                    instruction_pointer: callee.entry,
                    locals,
                });
            }
            Instruction::Return => {
                let returning_function = &bytecode.functions[function_index];
                let returned_value = if let Some(expected_type) = returning_function.return_type {
                    let value = pop_value(&mut stack)?;
                    if !value.matches_type(expected_type) {
                        return Err(format!(
                            "runtime return from '{}' has the wrong type",
                            returning_function.name
                        ));
                    }
                    Some(value)
                } else {
                    None
                };
                frames.pop();
                if frames.is_empty() {
                    if returned_value.is_some() {
                        return Err("main cannot return a value".to_string());
                    }
                    return Ok(());
                }
                if let Some(value) = returned_value {
                    stack.push(value);
                }
            }
            Instruction::Halt => {
                if bytecode.functions[function_index].name != "main" {
                    return Err("HALT is only valid in main".to_string());
                }
                return Ok(());
            }
        }
    }
    Err("execution ended without HALT or RETURN".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_source(source: &str) -> Result<String, String> {
        let bytecode = compile_source(source).map_err(|error| error.to_string())?;
        let mut output = Vec::new();
        execute(&bytecode, &mut output)?;
        String::from_utf8(output).map_err(|error| error.to_string())
    }

    fn test_bytecode(local_count: u16, instructions: Vec<Instruction>) -> Bytecode {
        let end = instructions.len();
        Bytecode {
            functions: vec![FunctionInfo {
                name: "main".to_string(),
                entry: 0,
                end,
                local_count,
                parameter_types: Vec::new(),
                return_type: None,
            }],
            instructions,
        }
    }

    #[test]
    fn compiles_and_runs_hello_world() {
        let source = r#"
            module hello;
            use std::io;
            fn main() { io::println("Hello from Otya!"); }
        "#;
        assert_eq!(run_source(source).unwrap(), "Hello from Otya!\n");
    }

    #[test]
    fn compiles_variables_and_integer_arithmetic() {
        let source = r#"
            use std::io;
            fn main() {
                let mut total: I32 = 10;
                total = total + 5 * 2;
                io::println(total);
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "20\n");
    }

    #[test]
    fn supports_boolean_comparisons() {
        let source = r#"
            use std::io;
            fn main() {
                let passed: Bool = 4 >= 3;
                io::println(passed);
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "true\n");
    }

    #[test]
    fn calls_functions_with_typed_parameters_and_separate_frames() {
        let source = r#"
            use std::io;
            fn main() {
                let label: Text = "Otya";
                announce(label);
                report(3, true);
            }
            fn announce(name: Text) {
                io::println(name);
            }
            fn report(count: I32, enabled: Bool) {
                if enabled {
                    io::println(count);
                }
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "Otya\n3\n");
    }

    #[test]
    fn supports_typed_return_values_and_calls_inside_expressions() {
        let source = r#"
            use std::io;
            fn main() {
                let total: I32 = add(20, multiply(3, 4));
                let message: Text = choose(true);
                io::println(total);
                io::println(message);
            }
            fn add(left: I32, right: I32) -> I32 {
                return left + right;
            }
            fn multiply(left: I32, right: I32) -> I32 {
                return left * right;
            }
            fn choose(enabled: Bool) -> Text {
                if enabled {
                    return "enabled";
                } else {
                    return "disabled";
                }
            }
        "#;
        let bytecode = compile_source(source).unwrap();
        let decoded = Bytecode::deserialize(&bytecode.serialize()).unwrap();
        let mut output = Vec::new();
        execute(&decoded, &mut output).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "56\nenabled\n");
    }

    #[test]
    fn rejects_wrong_and_missing_function_return_values() {
        let wrong = compile_source("fn main() {} fn value() -> Text { return 7; }")
            .unwrap_err()
            .to_string();
        assert!(wrong.contains("return expects Text"));

        let missing = compile_source("fn main() {} fn value() -> I32 { if true { return 7; } }")
            .unwrap_err()
            .to_string();
        assert!(missing.contains("must return Some(Int) on every reachable path"));

        let missing_expression = compile_source("fn main() {} fn value() -> I32 { return; }")
            .unwrap_err()
            .to_string();
        assert!(missing_expression.contains("must return a value of type Int"));
    }

    #[test]
    fn rejects_unit_functions_used_as_values() {
        let error = compile_source("fn main() { let result = announce(); } fn announce() {}")
            .unwrap_err()
            .to_string();
        assert!(error.contains("Unit function 'announce' cannot be used as a value"));
    }

    #[test]
    fn resolves_forward_function_calls_and_nested_calls() {
        let source = r#"
            use std::io;
            fn main() {
                first("ready");
            }
            fn first(message: Text) {
                second(message);
            }
            fn second(message: Text) {
                io::println(message);
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "ready\n");
    }

    #[test]
    fn rejects_wrong_function_argument_count_and_type() {
        let count_error = compile_source("fn main() { greet(); } fn greet(name: Text) {}")
            .unwrap_err()
            .to_string();
        assert!(count_error.contains("expects 1 argument"));

        let type_error = compile_source("fn main() { greet(42); } fn greet(name: Text) {}")
            .unwrap_err()
            .to_string();
        assert!(type_error.contains("expects argument type Text"));
    }

    #[test]
    fn rejects_duplicate_function_names_and_duplicate_parameters() {
        let function_error = compile_source("fn main() {} fn main() {}")
            .unwrap_err()
            .to_string();
        assert!(function_error.contains("declared more than once"));

        let parameter_error = compile_source("fn main() {} fn greet(x: I32, x: Text) {}")
            .unwrap_err()
            .to_string();
        assert!(parameter_error.contains("duplicate parameter"));
    }

    #[test]
    fn bounds_recursive_function_call_depth() {
        let source = "fn main() { repeat(); } fn repeat() { repeat(); }";
        let bytecode = compile_source(source).unwrap();
        let error = execute(&bytecode, &mut Vec::new()).unwrap_err();
        assert!(error.contains("maximum function call depth"));
    }

    #[test]
    fn rejects_values_returned_from_unit_functions() {
        let error = compile_source("fn main() { greet(); } fn greet() { return 1; }")
            .unwrap_err()
            .to_string();
        assert!(error.contains("Unit functions cannot return a value"));
    }

    #[test]
    fn bytecode_round_trip_preserves_user_functions() {
        let source = r#"
            use std::io;
            fn main() { greet("round trip"); }
            fn greet(value: Text) { io::println(value); }
        "#;
        let bytecode = compile_source(source).unwrap();
        let decoded = Bytecode::deserialize(&bytecode.serialize()).unwrap();
        let mut output = Vec::new();
        execute(&decoded, &mut output).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "round trip\n");
    }

    #[test]
    fn rejects_assignment_to_immutable_binding() {
        let error = compile_source("fn main() { let answer = 42; answer = 7; }")
            .unwrap_err()
            .to_string();
        assert!(error.contains("immutable"));
    }

    #[test]
    fn rejects_unknown_variables() {
        let error = compile_source("fn main() { io::println(missing); }")
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown variable"));
    }

    #[test]
    fn rejects_mixed_type_arithmetic() {
        let error = compile_source(r#"fn main() { let bad = "text" + 1; }"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("does not support operands"));
    }

    #[test]
    fn catches_division_by_zero_at_runtime() {
        let bytecode = compile_source("use std::io; fn main() { io::println(10 / 0); }").unwrap();
        let error = execute(&bytecode, &mut Vec::new()).unwrap_err();
        assert!(error.contains("division by zero"));
    }

    #[test]
    fn bytecode_round_trip_preserves_program() {
        let bytecode =
            compile_source(r#"use std::io; fn main() { io::println("round trip"); }"#).unwrap();
        let decoded = Bytecode::deserialize(&bytecode.serialize()).unwrap();
        let mut output = Vec::new();
        execute(&decoded, &mut output).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "round trip\n");
    }

    #[test]
    fn rejects_unterminated_strings() {
        let error = compile_source(r#"fn main() { io::println("unfinished); }"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("unterminated string"));
    }

    #[test]
    fn rejects_unsupported_entry_points() {
        let error = compile_source("fn start() {}").unwrap_err().to_string();
        assert!(error.contains("requires a fn main()"));
    }

    #[test]
    fn rejects_bytecode_stack_underflow_before_execution() {
        let bytecode = test_bytecode(0, vec![Instruction::Pop, Instruction::Halt]);
        let error = bytecode.verify().unwrap_err();
        assert!(error.contains("stack underflow"));
    }

    #[test]
    fn rejects_invalid_local_slots_before_execution() {
        let bytecode = test_bytecode(
            1,
            vec![Instruction::Load(1), Instruction::Print, Instruction::Halt],
        );
        let error = bytecode.verify().unwrap_err();
        assert!(error.contains("invalid local slot"));
    }

    #[test]
    fn rejects_instructions_after_terminal_opcode() {
        let bytecode = test_bytecode(0, vec![Instruction::Halt, Instruction::PushInt(1)]);
        let error = bytecode.verify().unwrap_err();
        assert!(error.contains("unreachable instructions"));
    }

    #[test]
    fn rejects_terminal_with_unbalanced_stack() {
        let bytecode = test_bytecode(
            0,
            vec![
                Instruction::PushText("leftover".to_string()),
                Instruction::Halt,
            ],
        );
        let error = bytecode.verify().unwrap_err();
        assert!(error.contains("leaves 1 value"));
    }

    #[test]
    fn supports_if_else_and_while_control_flow() {
        let source = r#"
            use std::io;
            fn main() {
                let mut count: I32 = 0;
                while count < 3 {
                    if count == 1 {
                        io::println("one");
                    } else {
                        io::println(count);
                    }
                    count = count + 1;
                }
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "0\none\n2\n");
    }

    #[test]
    fn scopes_variables_to_their_blocks() {
        let source = r#"
            use std::io;
            fn main() {
                let value = 10;
                if value == 10 {
                    let value = 20;
                    io::println(value);
                }
                io::println(value);
            }
        "#;
        assert_eq!(run_source(source).unwrap(), "20\n10\n");
    }

    #[test]
    fn bytecode_round_trip_preserves_control_flow() {
        let source = r#"
            use std::io;
            fn main() {
                let mut value = 0;
                while value < 2 {
                    if value == 0 {
                        io::println("start");
                    } else {
                        io::println("next");
                    }
                    value = value + 1;
                }
            }
        "#;
        let bytecode = compile_source(source).unwrap();
        let decoded = Bytecode::deserialize(&bytecode.serialize()).unwrap();
        let mut output = Vec::new();
        execute(&decoded, &mut output).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "start\nnext\n");
    }

    #[test]
    fn rejects_non_boolean_control_flow_conditions() {
        let if_error = compile_source("fn main() { if 1 { } }")
            .unwrap_err()
            .to_string();
        assert!(if_error.contains("if condition must be a Bool"));
        let while_error = compile_source("fn main() { while 1 { } }")
            .unwrap_err()
            .to_string();
        assert!(while_error.contains("while condition must be a Bool"));
    }

    #[test]
    fn rejects_invalid_jump_targets_before_execution() {
        let bytecode = test_bytecode(0, vec![Instruction::Jump(10), Instruction::Halt]);
        assert!(
            bytecode
                .verify()
                .unwrap_err()
                .contains("invalid instruction")
        );
    }

    #[test]
    fn return_stops_compilation_of_unreachable_statements() {
        let source = r#"use std::io; fn main() {
            io::println("before");
            return;
            io::println("after");
        }"#;
        assert_eq!(run_source(source).unwrap(), "before\n");
    }
}

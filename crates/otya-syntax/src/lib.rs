#![forbid(unsafe_code)]

//! The first Rust implementation of the Otya source-language front end.
//!
//! This crate deliberately implements a small, testable syntax subset. It does
//! not yet type-check programs, generate WebAssembly, or execute Otya code.

use std::mem::discriminant;

/// A byte range and one-based starting position in a source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

/// A source diagnostic produced by the lexer or parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
}

impl Diagnostic {
    /// Construct a diagnostic from a message and source span.
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

/// A module or type path, such as std::io or I32.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub segments: Vec<String>,
    pub span: Span,
}

/// A parsed Otya source file.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Program {
    pub module: Option<Path>,
    pub imports: Vec<Path>,
    pub functions: Vec<Function>,
}

/// A function declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<Path>,
    pub body: Block,
    pub span: Span,
}

/// A named, explicitly typed function parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub value_type: Path,
    pub span: Span,
}

/// A block containing statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub span: Span,
}

/// The statements implemented by the initial parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement {
    Let {
        name: String,
        mutable: bool,
        value_type: Option<Path>,
        value: Expression,
        span: Span,
    },
    Assignment {
        target: Path,
        value: Expression,
        span: Span,
    },
    Return {
        value: Option<Expression>,
        span: Span,
    },
    Expression {
        value: Expression,
        span: Span,
    },
    If {
        condition: Expression,
        then_branch: Block,
        else_branch: Option<Box<Statement>>,
        span: Span,
    },
    While {
        condition: Expression,
        body: Block,
        span: Span,
    },
    Block(Block),
}

/// Expressions supported by the initial parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expression {
    Name(Path),
    Number(String, Span),
    Text(String, Span),
    Bool(bool, Span),
    Call {
        callee: Box<Expression>,
        arguments: Vec<Expression>,
        span: Span,
    },
    Unary {
        operator: UnaryOperator,
        operand: Box<Expression>,
        span: Span,
    },
    Binary {
        left: Box<Expression>,
        operator: BinaryOperator,
        right: Box<Expression>,
        span: Span,
    },
}

impl Expression {
    pub fn span(&self) -> Span {
        match self {
            Self::Name(path) => path.span,
            Self::Number(_, span) | Self::Text(_, span) | Self::Bool(_, span) => *span,
            Self::Call { span, .. } | Self::Unary { span, .. } | Self::Binary { span, .. } => *span,
        }
    }
}

/// Binary operators and their parser precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperator {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Prefix operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperator {
    Negate,
    Not,
}

/// Parse a complete Otya source file into an abstract syntax tree.
pub fn parse(source: &str) -> Result<Program, Diagnostic> {
    let tokens = Lexer::new(source).lex()?;
    Parser::new(tokens).parse_program()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokenKind {
    Identifier(String),
    Number(String),
    Text(String),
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
    Equal,
    EqualEqual,
    Bang,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    AndAnd,
    OrOr,
    Plus,
    Minus,
    Star,
    Slash,
    Eof,
}

impl TokenKind {
    fn description(&self) -> &'static str {
        match self {
            Self::Identifier(_) => "identifier",
            Self::Number(_) => "number",
            Self::Text(_) => "text literal",
            Self::Module => "module keyword",
            Self::Use => "use keyword",
            Self::Fn => "fn keyword",
            Self::Let => "let keyword",
            Self::Mut => "mut keyword",
            Self::Return => "return keyword",
            Self::If => "if keyword",
            Self::Else => "else keyword",
            Self::While => "while keyword",
            Self::True => "true literal",
            Self::False => "false literal",
            Self::LParen => "left parenthesis",
            Self::RParen => "right parenthesis",
            Self::LBrace => "left brace",
            Self::RBrace => "right brace",
            Self::Colon => "colon",
            Self::ColonColon => "path separator",
            Self::Semicolon => "semicolon",
            Self::Comma => "comma",
            Self::Arrow => "return arrow",
            Self::Equal => "equals sign",
            Self::EqualEqual => "equality operator",
            Self::Bang => "not operator",
            Self::BangEqual => "inequality operator",
            Self::Less => "less-than operator",
            Self::LessEqual => "less-or-equal operator",
            Self::Greater => "greater-than operator",
            Self::GreaterEqual => "greater-or-equal operator",
            Self::AndAnd => "logical and operator",
            Self::OrOr => "logical or operator",
            Self::Plus => "plus operator",
            Self::Minus => "minus operator",
            Self::Star => "multiply operator",
            Self::Slash => "divide operator",
            Self::Eof => "end of file",
        }
    }

    fn same_variant(&self, other: &Self) -> bool {
        discriminant(self) == discriminant(other)
    }
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    span: Span,
}

struct Lexer<'a> {
    source: &'a str,
    characters: Vec<(usize, char)>,
    cursor: usize,
    line: usize,
    column: usize,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            characters: source.char_indices().collect(),
            cursor: 0,
            line: 1,
            column: 1,
        }
    }

    fn lex(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();

        loop {
            self.skip_ignored();

            if self.peek_char().is_none() {
                let position = self.position();
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: Span {
                        start: position.0,
                        end: position.0,
                        line: position.1,
                        column: position.2,
                    },
                });
                return Ok(tokens);
            }

            tokens.push(self.next_token()?);
        }
    }

    fn next_token(&mut self) -> Result<Token, Diagnostic> {
        let start = self.position();
        let character = self.advance().expect("next_token is not called at EOF");

        let kind = match character {
            ch if ch.is_alphabetic() || ch == '_' => self.identifier(ch),
            ch if ch.is_ascii_digit() => self.number(ch),
            '"' => self.text_literal(start)?,
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            ';' => TokenKind::Semicolon,
            ',' => TokenKind::Comma,
            '+' => TokenKind::Plus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            ':' => {
                if self.take_if(':') {
                    TokenKind::ColonColon
                } else {
                    TokenKind::Colon
                }
            }
            '-' => {
                if self.take_if('>') {
                    TokenKind::Arrow
                } else {
                    TokenKind::Minus
                }
            }
            '=' => {
                if self.take_if('=') {
                    TokenKind::EqualEqual
                } else {
                    TokenKind::Equal
                }
            }
            '!' => {
                if self.take_if('=') {
                    TokenKind::BangEqual
                } else {
                    TokenKind::Bang
                }
            }
            '<' => {
                if self.take_if('=') {
                    TokenKind::LessEqual
                } else {
                    TokenKind::Less
                }
            }
            '>' => {
                if self.take_if('=') {
                    TokenKind::GreaterEqual
                } else {
                    TokenKind::Greater
                }
            }
            '&' if self.take_if('&') => TokenKind::AndAnd,
            '|' if self.take_if('|') => TokenKind::OrOr,
            other => {
                return Err(Diagnostic::new(
                    format!("unexpected character {other}"),
                    self.span_from(start),
                ));
            }
        };

        Ok(Token {
            kind,
            span: self.span_from(start),
        })
    }

    fn identifier(&mut self, first: char) -> TokenKind {
        let mut value = String::from(first);

        while let Some(character) = self.peek_char() {
            if character.is_alphanumeric() || character == '_' {
                value.push(self.advance().expect("peeked character exists"));
            } else {
                break;
            }
        }

        match value.as_str() {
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
            _ => TokenKind::Identifier(value),
        }
    }

    fn number(&mut self, first: char) -> TokenKind {
        let mut value = String::from(first);

        while let Some(character) = self.peek_char() {
            if character.is_ascii_digit() {
                value.push(self.advance().expect("peeked character exists"));
            } else {
                break;
            }
        }

        if self.peek_char() == Some('.')
            && self
                .peek_next_char()
                .map(|character| character.is_ascii_digit())
                .unwrap_or(false)
        {
            value.push(self.advance().expect("decimal point exists"));
            while let Some(character) = self.peek_char() {
                if character.is_ascii_digit() {
                    value.push(self.advance().expect("peeked character exists"));
                } else {
                    break;
                }
            }
        }

        TokenKind::Number(value)
    }

    fn text_literal(&mut self, start: (usize, usize, usize)) -> Result<TokenKind, Diagnostic> {
        let mut value = String::new();

        loop {
            match self.advance() {
                Some('"') => return Ok(TokenKind::Text(value)),
                Some('\n') => {
                    return Err(Diagnostic::new(
                        "newline in text literal; use \\n for a newline",
                        self.span_from(start),
                    ));
                }
                Some('\\') => {
                    let escaped = self.advance().ok_or_else(|| {
                        Diagnostic::new("unterminated escape sequence", self.span_from(start))
                    })?;
                    let decoded = match escaped {
                        '"' => '"',
                        '\\' => '\\',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        other => {
                            return Err(Diagnostic::new(
                                format!("unsupported escape sequence: \\{other}"),
                                self.span_from(start),
                            ));
                        }
                    };
                    value.push(decoded);
                }
                Some(character) => value.push(character),
                None => {
                    return Err(Diagnostic::new(
                        "unterminated text literal",
                        self.span_from(start),
                    ));
                }
            }
        }
    }

    fn skip_ignored(&mut self) {
        loop {
            while self.peek_char().map(char::is_whitespace).unwrap_or(false) {
                self.advance();
            }

            if self.peek_char() == Some('/') && self.peek_next_char() == Some('/') {
                while let Some(character) = self.advance() {
                    if character == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn take_if(&mut self, expected: char) -> bool {
        if self.peek_char() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.characters
            .get(self.cursor)
            .map(|(_, character)| *character)
    }

    fn peek_next_char(&self) -> Option<char> {
        self.characters
            .get(self.cursor + 1)
            .map(|(_, character)| *character)
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek_char()?;
        self.cursor += 1;

        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }

        Some(character)
    }

    fn position(&self) -> (usize, usize, usize) {
        let byte = self
            .characters
            .get(self.cursor)
            .map(|(byte, _)| *byte)
            .unwrap_or(self.source.len());
        (byte, self.line, self.column)
    }

    fn span_from(&self, start: (usize, usize, usize)) -> Span {
        Span {
            start: start.0,
            end: self.position().0,
            line: start.1,
            column: start.2,
        }
    }
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, cursor: 0 }
    }

    fn parse_program(mut self) -> Result<Program, Diagnostic> {
        let mut program = Program::default();

        if self.check(&TokenKind::Module) {
            self.advance();
            program.module = Some(self.parse_path()?);
            self.expect(TokenKind::Semicolon)?;
        }

        while self.check(&TokenKind::Use) {
            self.advance();
            program.imports.push(self.parse_path()?);
            self.expect(TokenKind::Semicolon)?;
        }

        while !self.check(&TokenKind::Eof) {
            program.functions.push(self.parse_function()?);
        }

        Ok(program)
    }

    fn parse_function(&mut self) -> Result<Function, Diagnostic> {
        let start = self.expect(TokenKind::Fn)?.span;
        let (name, _) = self.expect_identifier("expected a function name")?;
        self.expect(TokenKind::LParen)?;

        let mut parameters = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let parameter_start = self.current().span;
                let (parameter_name, _) = self.expect_identifier("expected a parameter name")?;
                self.expect(TokenKind::Colon)?;
                let value_type = self.parse_path()?;
                let parameter_span = merge_spans(parameter_start, value_type.span);
                parameters.push(Parameter {
                    name: parameter_name,
                    value_type,
                    span: parameter_span,
                });

                if self.consume(&TokenKind::Comma).is_none() {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }

        self.expect(TokenKind::RParen)?;
        let return_type = if self.consume(&TokenKind::Arrow).is_some() {
            Some(self.parse_path()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = merge_spans(start, body.span);

        Ok(Function {
            name,
            parameters,
            return_type,
            body,
            span,
        })
    }

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let start = self.expect(TokenKind::LBrace)?.span;
        let mut statements = Vec::new();

        while !self.check(&TokenKind::RBrace) {
            if self.check(&TokenKind::Eof) {
                return Err(self.error("expected a right brace before end of file"));
            }
            statements.push(self.parse_statement()?);
        }

        let end = self.expect(TokenKind::RBrace)?.span;
        Ok(Block {
            statements,
            span: merge_spans(start, end),
        })
    }

    fn parse_statement(&mut self) -> Result<Statement, Diagnostic> {
        if self.check(&TokenKind::Let) {
            return self.parse_let_statement();
        }
        if self.check(&TokenKind::Return) {
            return self.parse_return_statement();
        }
        if self.check(&TokenKind::If) {
            return self.parse_if_statement();
        }
        if self.check(&TokenKind::While) {
            return self.parse_while_statement();
        }
        if self.check(&TokenKind::LBrace) {
            return Ok(Statement::Block(self.parse_block()?));
        }

        let expression = self.parse_expression(0)?;
        if self.consume(&TokenKind::Equal).is_some() {
            let target = match expression {
                Expression::Name(path) => path,
                other => {
                    return Err(Diagnostic::new(
                        "assignment target must be a name or module path",
                        other.span(),
                    ));
                }
            };
            let value = self.parse_expression(0)?;
            let end = self.expect(TokenKind::Semicolon)?.span;
            let span = merge_spans(target.span, end);
            return Ok(Statement::Assignment {
                target,
                value,
                span,
            });
        }

        let end = self.expect(TokenKind::Semicolon)?.span;
        let span = merge_spans(expression.span(), end);
        Ok(Statement::Expression {
            value: expression,
            span,
        })
    }

    fn parse_let_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.expect(TokenKind::Let)?.span;
        let mutable = self.consume(&TokenKind::Mut).is_some();
        let (name, _) = self.expect_identifier("expected a binding name")?;
        let value_type = if self.consume(&TokenKind::Colon).is_some() {
            Some(self.parse_path()?)
        } else {
            None
        };
        self.expect(TokenKind::Equal)?;
        let value = self.parse_expression(0)?;
        let end = self.expect(TokenKind::Semicolon)?.span;

        Ok(Statement::Let {
            name,
            mutable,
            value_type,
            value,
            span: merge_spans(start, end),
        })
    }

    fn parse_return_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.expect(TokenKind::Return)?.span;
        let value = if self.check(&TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expression(0)?)
        };
        let end = self.expect(TokenKind::Semicolon)?.span;

        Ok(Statement::Return {
            value,
            span: merge_spans(start, end),
        })
    }

    fn parse_if_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.expect(TokenKind::If)?.span;
        let condition = self.parse_expression(0)?;
        let then_branch = self.parse_block()?;
        let else_branch = if self.consume(&TokenKind::Else).is_some() {
            if self.check(&TokenKind::If) {
                Some(Box::new(self.parse_if_statement()?))
            } else {
                Some(Box::new(Statement::Block(self.parse_block()?)))
            }
        } else {
            None
        };
        let end = else_branch
            .as_ref()
            .map(|branch| statement_span(branch))
            .unwrap_or(then_branch.span);

        Ok(Statement::If {
            condition,
            then_branch,
            else_branch,
            span: merge_spans(start, end),
        })
    }

    fn parse_while_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.expect(TokenKind::While)?.span;
        let condition = self.parse_expression(0)?;
        let body = self.parse_block()?;

        Ok(Statement::While {
            condition,
            span: merge_spans(start, body.span),
            body,
        })
    }

    fn parse_expression(&mut self, minimum_precedence: u8) -> Result<Expression, Diagnostic> {
        let mut left = self.parse_prefix_expression()?;

        loop {
            if self.check(&TokenKind::LParen) {
                left = self.finish_call(left)?;
                continue;
            }

            let Some((operator, precedence)) = binary_operator(&self.current().kind) else {
                break;
            };
            if precedence < minimum_precedence {
                break;
            }

            self.advance();
            let right = self.parse_expression(precedence + 1)?;
            let span = merge_spans(left.span(), right.span());
            left = Expression::Binary {
                left: Box::new(left),
                operator,
                right: Box::new(right),
                span,
            };
        }

        Ok(left)
    }

    fn parse_prefix_expression(&mut self) -> Result<Expression, Diagnostic> {
        let token = self.current().clone();

        match token.kind.clone() {
            TokenKind::Minus | TokenKind::Bang => {
                self.advance();
                let operator = if matches!(&token.kind, TokenKind::Minus) {
                    UnaryOperator::Negate
                } else {
                    UnaryOperator::Not
                };
                let operand = self.parse_expression(7)?;
                let span = merge_spans(token.span, operand.span());
                Ok(Expression::Unary {
                    operator,
                    operand: Box::new(operand),
                    span,
                })
            }
            TokenKind::Number(value) => {
                self.advance();
                Ok(Expression::Number(value, token.span))
            }
            TokenKind::Text(value) => {
                self.advance();
                Ok(Expression::Text(value, token.span))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expression::Bool(true, token.span))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expression::Bool(false, token.span))
            }
            TokenKind::Identifier(_) => {
                let path = self.parse_path()?;
                Ok(Expression::Name(path))
            }
            TokenKind::LParen => {
                self.advance();
                let expression = self.parse_expression(0)?;
                self.expect(TokenKind::RParen)?;
                Ok(expression)
            }
            _ => Err(self.error("expected an expression")),
        }
    }

    fn finish_call(&mut self, callee: Expression) -> Result<Expression, Diagnostic> {
        self.expect(TokenKind::LParen)?;
        let mut arguments = Vec::new();

        if !self.check(&TokenKind::RParen) {
            loop {
                arguments.push(self.parse_expression(0)?);
                if self.consume(&TokenKind::Comma).is_none() {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }

        let end = self.expect(TokenKind::RParen)?.span;
        let span = merge_spans(callee.span(), end);

        Ok(Expression::Call {
            callee: Box::new(callee),
            arguments,
            span,
        })
    }

    fn parse_path(&mut self) -> Result<Path, Diagnostic> {
        let (first, first_span) = self.expect_identifier("expected a name")?;
        let mut segments = vec![first];
        let mut end = first_span;

        while self.consume(&TokenKind::ColonColon).is_some() {
            let (segment, segment_span) =
                self.expect_identifier("expected a name after the path separator")?;
            segments.push(segment);
            end = segment_span;
        }

        Ok(Path {
            segments,
            span: merge_spans(first_span, end),
        })
    }

    fn expect_identifier(&mut self, message: &str) -> Result<(String, Span), Diagnostic> {
        let token = self.current().clone();
        if let TokenKind::Identifier(value) = token.kind {
            self.advance();
            Ok((value, token.span))
        } else {
            Err(self.error(message))
        }
    }

    fn expect(&mut self, expected: TokenKind) -> Result<Token, Diagnostic> {
        if self.check(&expected) {
            Ok(self.advance())
        } else {
            Err(self.error(&format!(
                "expected {}, found {}",
                expected.description(),
                self.current().kind.description()
            )))
        }
    }

    fn consume(&mut self, expected: &TokenKind) -> Option<Token> {
        if self.check(expected) {
            Some(self.advance())
        } else {
            None
        }
    }

    fn check(&self, expected: &TokenKind) -> bool {
        self.current().kind.same_variant(expected)
    }

    fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }

    fn advance(&mut self) -> Token {
        let token = self.current().clone();
        if !self.check(&TokenKind::Eof) {
            self.cursor += 1;
        }
        token
    }

    fn error(&self, message: &str) -> Diagnostic {
        Diagnostic::new(message, self.current().span)
    }
}

fn binary_operator(kind: &TokenKind) -> Option<(BinaryOperator, u8)> {
    match kind {
        TokenKind::OrOr => Some((BinaryOperator::Or, 1)),
        TokenKind::AndAnd => Some((BinaryOperator::And, 2)),
        TokenKind::EqualEqual => Some((BinaryOperator::Equal, 3)),
        TokenKind::BangEqual => Some((BinaryOperator::NotEqual, 3)),
        TokenKind::Less => Some((BinaryOperator::Less, 4)),
        TokenKind::LessEqual => Some((BinaryOperator::LessEqual, 4)),
        TokenKind::Greater => Some((BinaryOperator::Greater, 4)),
        TokenKind::GreaterEqual => Some((BinaryOperator::GreaterEqual, 4)),
        TokenKind::Plus => Some((BinaryOperator::Add, 5)),
        TokenKind::Minus => Some((BinaryOperator::Subtract, 5)),
        TokenKind::Star => Some((BinaryOperator::Multiply, 6)),
        TokenKind::Slash => Some((BinaryOperator::Divide, 6)),
        _ => None,
    }
}

fn merge_spans(start: Span, end: Span) -> Span {
    Span {
        start: start.start,
        end: end.end,
        line: start.line,
        column: start.column,
    }
}

fn statement_span(statement: &Statement) -> Span {
    match statement {
        Statement::Let { span, .. }
        | Statement::Assignment { span, .. }
        | Statement::Return { span, .. }
        | Statement::Expression { span, .. }
        | Statement::If { span, .. }
        | Statement::While { span, .. } => *span,
        Statement::Block(block) => block.span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = r#"
module hello;

use std::io;

fn main() {
    io::println("Hello from Otya!");
}
"#;

    #[test]
    fn parses_the_documented_hello_program() {
        let program = parse(HELLO).expect("hello.ot should parse");

        assert_eq!(
            program
                .module
                .as_ref()
                .map(|module| module.segments.as_slice()),
            Some(&["hello".to_string()][..])
        );
        assert_eq!(program.imports.len(), 1);
        assert_eq!(program.imports[0].segments, ["std", "io"]);
        assert_eq!(program.functions.len(), 1);
        assert_eq!(program.functions[0].name, "main");
        assert_eq!(program.functions[0].body.statements.len(), 1);

        match &program.functions[0].body.statements[0] {
            Statement::Expression {
                value:
                    Expression::Call {
                        callee, arguments, ..
                    },
                ..
            } => {
                assert!(matches!(
                    callee.as_ref(),
                    Expression::Name(path) if path.segments == ["io", "println"]
                ));
                assert!(matches!(
                    arguments.first(),
                    Some(Expression::Text(value, _)) if value == "Hello from Otya!"
                ));
            }
            other => panic!("expected a call expression, found {other:?}"),
        }
    }

    #[test]
    fn parses_functions_variables_and_control_flow() {
        let source = r#"
fn count() -> I32 {
    let mut value: I32 = 0;
    while value < 3 {
        value = value + 1;
    }
    if value == 3 {
        return value;
    } else {
        return 0;
    }
}
"#;

        let program = parse(source).expect("control-flow program should parse");
        assert_eq!(program.functions.len(), 1);
        assert_eq!(program.functions[0].body.statements.len(), 3);
        assert!(matches!(
            program.functions[0].body.statements[0],
            Statement::Let { mutable: true, .. }
        ));
        assert!(matches!(
            program.functions[0].body.statements[1],
            Statement::While { .. }
        ));
        assert!(matches!(
            program.functions[0].body.statements[2],
            Statement::If {
                else_branch: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn multiplication_binds_more_tightly_than_addition() {
        let source = "fn calculate() -> I32 { return 1 + 2 * 3; }";
        let program = parse(source).expect("arithmetic expression should parse");
        let statement = &program.functions[0].body.statements[0];

        let Statement::Return {
            value: Some(Expression::Binary {
                operator, right, ..
            }),
            ..
        } = statement
        else {
            panic!("expected a binary return expression");
        };

        assert_eq!(*operator, BinaryOperator::Add);
        assert!(matches!(
            right.as_ref(),
            Expression::Binary {
                operator: BinaryOperator::Multiply,
                ..
            }
        ));
    }

    #[test]
    fn decodes_supported_text_escapes() {
        let program = parse(r#"fn text() { print("first\nsecond\tcolumn"); }"#)
            .expect("escaped text should parse");
        let Statement::Expression {
            value: Expression::Call { arguments, .. },
            ..
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected a call expression");
        };

        assert!(matches!(
            arguments.first(),
            Some(Expression::Text(value, _)) if value == "first\nsecond\tcolumn"
        ));
    }

    #[test]
    fn reports_unterminated_text_with_source_position() {
        let error = parse("fn main() {\n    print(\"unfinished);")
            .expect_err("unterminated text must fail");

        assert!(error.message.contains("unterminated text literal"));
        assert_eq!(error.span.line, 2);
        assert_eq!(error.span.column, 11);
    }

    #[test]
    fn rejects_missing_statement_terminator() {
        let error =
            parse("fn main() { let value = 1 }").expect_err("a let statement requires a semicolon");

        assert!(error.message.contains("expected semicolon"));
    }

    #[test]
    fn ignores_line_comments() {
        let program = parse("// header\nfn main() { // body\n    return;\n}")
            .expect("line comments should be ignored");
        assert_eq!(program.functions.len(), 1);
    }
}

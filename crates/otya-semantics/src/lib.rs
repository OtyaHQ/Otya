#![forbid(unsafe_code)]

//! Static name resolution and type checking for the first Otya language subset.

use std::collections::HashMap;

use otya_syntax::{
    BinaryOperator, Block, Diagnostic, Expression, Function, Path, Program, Span, Statement,
    UnaryOperator,
};

/// Types supported by the initial Otya checker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    I32,
    I64,
    U32,
    U64,
    F32,
    F64,
    Bool,
    Text,
    Unit,
    Error,
}

impl Type {
    fn is_integer(&self) -> bool {
        matches!(self, Self::I32 | Self::I64 | Self::U32 | Self::U64)
    }

    fn is_numeric(&self) -> bool {
        self.is_integer() || matches!(self, Self::F32 | Self::F64)
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::I32 => "I32",
            Self::I64 => "I64",
            Self::U32 => "U32",
            Self::U64 => "U64",
            Self::F32 => "F32",
            Self::F64 => "F64",
            Self::Bool => "Bool",
            Self::Text => "Text",
            Self::Unit => "Unit",
            Self::Error => "<error>",
        };
        formatter.write_str(name)
    }
}

#[derive(Clone, Debug)]
struct FunctionSignature {
    parameters: Vec<Type>,
    return_type: Type,
    span: Span,
}

#[derive(Clone, Debug)]
struct Binding {
    value_type: Type,
    mutable: bool,
}

/// Type-check a parsed Otya program.
///
/// Validates local names, function calls, primitive types, mutability,
/// return values, and the first standard I/O interface.
pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    Checker::new(program).check_program(program)
}

struct Checker {
    signatures: HashMap<String, FunctionSignature>,
    scopes: Vec<HashMap<String, Binding>>,
    diagnostics: Vec<Diagnostic>,
    current_return_type: Type,
    has_io_import: bool,
}

impl Checker {
    fn new(program: &Program) -> Self {
        let has_io_import = program
            .imports
            .iter()
            .any(|path| path.segments == ["std", "io"] || path.segments == ["io"]);
        Self {
            signatures: HashMap::new(),
            scopes: Vec::new(),
            diagnostics: Vec::new(),
            current_return_type: Type::Unit,
            has_io_import,
        }
    }

    fn check_program(mut self, program: &Program) -> Result<(), Vec<Diagnostic>> {
        self.collect_signatures(program);
        for function in &program.functions {
            self.check_function(function);
        }

        if let Some(main) = self.signatures.get("main").cloned() {
            if !main.parameters.is_empty() {
                self.error(
                    "the entry function main must not take parameters in this target",
                    main.span,
                );
            }
            if main.return_type != Type::Unit {
                self.error(
                    "the entry function main must return Unit in this target",
                    main.span,
                );
            }
        }

        if self.diagnostics.is_empty() {
            Ok(())
        } else {
            Err(self.diagnostics)
        }
    }

    fn collect_signatures(&mut self, program: &Program) {
        for function in &program.functions {
            let mut parameters = Vec::with_capacity(function.parameters.len());
            for parameter in &function.parameters {
                parameters.push(self.resolve_type(&parameter.value_type));
            }
            let return_type = match &function.return_type {
                Some(path) => self.resolve_type(path),
                None => Type::Unit,
            };

            if self.signatures.contains_key(&function.name) {
                self.error(
                    format!("function {} is declared more than once", function.name),
                    function.span,
                );
                continue;
            }

            self.signatures.insert(
                function.name.clone(),
                FunctionSignature {
                    parameters,
                    return_type,
                    span: function.span,
                },
            );
        }
    }

    fn resolve_type(&mut self, path: &Path) -> Type {
        if path.segments.len() != 1 {
            self.error(format!("unknown type {}", path_name(path)), path.span);
            return Type::Error;
        }
        match path.segments[0].as_str() {
            "I32" => Type::I32,
            "I64" => Type::I64,
            "U32" => Type::U32,
            "U64" => Type::U64,
            "F32" => Type::F32,
            "F64" => Type::F64,
            "Bool" => Type::Bool,
            "Text" => Type::Text,
            "Unit" => Type::Unit,
            name => {
                self.error(format!("unknown type {name}"), path.span);
                Type::Error
            }
        }
    }

    fn check_function(&mut self, function: &Function) {
        let Some(signature) = self.signatures.get(&function.name).cloned() else {
            return;
        };
        self.current_return_type = signature.return_type;
        self.scopes.clear();
        self.scopes.push(HashMap::new());

        for (parameter, parameter_type) in function.parameters.iter().zip(signature.parameters) {
            self.insert_binding(
                parameter.name.clone(),
                Binding {
                    value_type: parameter_type,
                    mutable: false,
                },
                parameter.span,
            );
        }

        let definitely_returns = self.check_block(&function.body, false);
        if self.current_return_type != Type::Unit && !definitely_returns {
            self.error(
                format!(
                    "function {} must return {} on every path",
                    function.name, self.current_return_type
                ),
                function.body.span,
            );
        }
    }

    fn check_block(&mut self, block: &Block, create_scope: bool) -> bool {
        if create_scope {
            self.scopes.push(HashMap::new());
        }
        let mut definitely_returns = false;

        for statement in &block.statements {
            if definitely_returns {
                self.error("unreachable statement", statement_span(statement));
                break;
            }
            definitely_returns = self.check_statement(statement);
        }

        if create_scope {
            self.scopes.pop();
        }
        definitely_returns
    }

    fn check_statement(&mut self, statement: &Statement) -> bool {
        match statement {
            Statement::Let {
                name,
                mutable,
                value_type,
                value,
                span,
            } => {
                let annotation = value_type.as_ref().map(|path| self.resolve_type(path));
                let inferred = self.check_expression(value, annotation.as_ref());
                if let Some(expected) = annotation.as_ref() {
                    self.expect_type(
                        expected.clone(),
                        inferred.clone(),
                        value.span(),
                        "binding value",
                    );
                }
                let final_type = annotation.unwrap_or(inferred);
                self.insert_binding(
                    name.clone(),
                    Binding {
                        value_type: final_type,
                        mutable: *mutable,
                    },
                    *span,
                );
                false
            }
            Statement::Assignment { target, value, .. } => {
                if target.segments.len() != 1 {
                    self.error("assignment target must be a local variable", target.span);
                    self.check_expression(value, None);
                    return false;
                }
                let name = &target.segments[0];
                match self.lookup_binding(name).cloned() {
                    Some(binding) => {
                        if !binding.mutable {
                            self.error(
                                format!("cannot assign to immutable binding {name}; use let mut"),
                                target.span,
                            );
                        }
                        let actual = self.check_expression(value, Some(&binding.value_type));
                        self.expect_type(
                            binding.value_type,
                            actual,
                            value.span(),
                            "assignment value",
                        );
                    }
                    None => {
                        self.error(format!("unknown variable {name}"), target.span);
                        self.check_expression(value, None);
                    }
                }
                false
            }
            Statement::Return { value, span } => {
                match value {
                    Some(expression) => {
                        let expected = self.current_return_type.clone();
                        let actual = self.check_expression(expression, Some(&expected));
                        self.expect_type(
                            expected.clone(),
                            actual,
                            expression.span(),
                            "return value",
                        );
                        if expected == Type::Unit {
                            self.error("a Unit function cannot return a value", expression.span());
                        }
                    }
                    None if self.current_return_type != Type::Unit => {
                        self.error(
                            format!(
                                "return value of type {} is required",
                                self.current_return_type
                            ),
                            *span,
                        );
                    }
                    None => {}
                }
                true
            }
            Statement::Expression { value, .. } => {
                self.check_expression(value, None);
                false
            }
            Statement::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let condition_type = self.check_expression(condition, Some(&Type::Bool));
                self.expect_type(Type::Bool, condition_type, condition.span(), "if condition");
                let then_returns = self.check_block(then_branch, true);
                let else_returns = else_branch
                    .as_ref()
                    .map(|branch| self.check_statement(branch))
                    .unwrap_or(false);
                then_returns && else_returns
            }
            Statement::While {
                condition, body, ..
            } => {
                let condition_type = self.check_expression(condition, Some(&Type::Bool));
                self.expect_type(
                    Type::Bool,
                    condition_type,
                    condition.span(),
                    "while condition",
                );
                self.check_block(body, true);
                false
            }
            Statement::Block(block) => self.check_block(block, true),
        }
    }

    fn check_expression(&mut self, expression: &Expression, expected: Option<&Type>) -> Type {
        match expression {
            Expression::Name(path) => {
                if path.segments.len() != 1 {
                    self.error(format!("unknown value {}", path_name(path)), path.span);
                    return Type::Error;
                }
                match self.lookup_binding(&path.segments[0]) {
                    Some(binding) => binding.value_type.clone(),
                    None => {
                        self.error(format!("unknown variable {}", path.segments[0]), path.span);
                        Type::Error
                    }
                }
            }
            Expression::Number(value, span) => {
                let inferred = if value.contains('.') {
                    match expected {
                        Some(Type::F32) => Type::F32,
                        Some(Type::F64) => Type::F64,
                        _ => Type::F64,
                    }
                } else {
                    match expected {
                        Some(ty) if ty.is_integer() => ty.clone(),
                        _ => Type::I32,
                    }
                };
                self.check_numeric_literal(value, &inferred, *span);
                inferred
            }
            Expression::Text(_, _) => Type::Text,
            Expression::Bool(_, _) => Type::Bool,
            Expression::Call {
                callee,
                arguments,
                span,
            } => self.check_call(callee, arguments, *span),
            Expression::Unary {
                operator,
                operand,
                span,
            } => {
                let operand_type = self.check_expression(operand, None);
                match operator {
                    UnaryOperator::Negate if operand_type.is_numeric() => operand_type,
                    UnaryOperator::Not if operand_type == Type::Bool => Type::Bool,
                    UnaryOperator::Negate => {
                        self.error(
                            format!("unary minus requires a numeric value, found {operand_type}"),
                            *span,
                        );
                        Type::Error
                    }
                    UnaryOperator::Not => {
                        self.error(
                            format!("unary not requires Bool, found {operand_type}"),
                            *span,
                        );
                        Type::Error
                    }
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
                span,
            } => {
                let left_type = self.check_expression(left, None);
                let right_type = self.check_expression(right, Some(&left_type));
                self.check_binary_types(*operator, &left_type, &right_type, *span)
            }
        }
    }

    fn check_call(&mut self, callee: &Expression, arguments: &[Expression], span: Span) -> Type {
        let Expression::Name(path) = callee else {
            self.error(
                "only named functions can be called in this language version",
                span,
            );
            for argument in arguments {
                self.check_expression(argument, None);
            }
            return Type::Error;
        };

        let path_value = path_name(path);
        if self.is_io_print(path) {
            if arguments.len() != 1 {
                self.error(
                    format!("{path_value} expects exactly one Text argument"),
                    span,
                );
                for argument in arguments {
                    self.check_expression(argument, None);
                }
                return Type::Error;
            }
            let actual = self.check_expression(&arguments[0], Some(&Type::Text));
            self.expect_type(Type::Text, actual, arguments[0].span(), "print argument");
            return Type::Unit;
        }

        if path.segments.len() != 1 {
            self.error(format!("unknown function {path_value}"), path.span);
            for argument in arguments {
                self.check_expression(argument, None);
            }
            return Type::Error;
        }

        let name = &path.segments[0];
        let Some(signature) = self.signatures.get(name).cloned() else {
            self.error(format!("unknown function {name}"), path.span);
            for argument in arguments {
                self.check_expression(argument, None);
            }
            return Type::Error;
        };

        if arguments.len() != signature.parameters.len() {
            self.error(
                format!(
                    "function {name} expects {} argument(s), found {}",
                    signature.parameters.len(),
                    arguments.len()
                ),
                span,
            );
        }

        for (index, argument) in arguments.iter().enumerate() {
            let expected = signature.parameters.get(index);
            let actual = self.check_expression(argument, expected);
            if let Some(expected) = expected {
                self.expect_type(
                    expected.clone(),
                    actual,
                    argument.span(),
                    &format!("argument {}", index + 1),
                );
            }
        }
        signature.return_type
    }

    fn is_io_print(&mut self, path: &Path) -> bool {
        let Some(name) = path.segments.last() else {
            return false;
        };
        if name != "print" && name != "println" {
            return false;
        }

        let qualified =
            path.segments == ["io", name.as_str()] || path.segments == ["std", "io", name.as_str()];
        if !qualified {
            return false;
        }

        if !self.has_io_import {
            self.error("the I/O interface requires use std::io;", path.span);
            return false;
        }
        true
    }

    fn check_binary_types(
        &mut self,
        operator: BinaryOperator,
        left: &Type,
        right: &Type,
        span: Span,
    ) -> Type {
        use BinaryOperator as Op;
        if left == &Type::Error || right == &Type::Error {
            return Type::Error;
        }

        match operator {
            Op::Add | Op::Subtract | Op::Multiply | Op::Divide => {
                if left == right && left.is_numeric() {
                    left.clone()
                } else {
                    self.error(
                        format!("arithmetic operator requires matching numeric types, found {left} and {right}"),
                        span,
                    );
                    Type::Error
                }
            }
            Op::And | Op::Or => {
                if left == &Type::Bool && right == &Type::Bool {
                    Type::Bool
                } else {
                    self.error(
                        format!(
                            "logical operator requires Bool operands, found {left} and {right}"
                        ),
                        span,
                    );
                    Type::Error
                }
            }
            Op::Equal | Op::NotEqual => {
                if left == right {
                    Type::Bool
                } else {
                    self.error(format!("cannot compare {left} with {right}"), span);
                    Type::Error
                }
            }
            Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual => {
                if left == right && left.is_numeric() {
                    Type::Bool
                } else {
                    self.error(
                        format!("ordered comparison requires matching numeric types, found {left} and {right}"),
                        span,
                    );
                    Type::Error
                }
            }
        }
    }

    fn check_numeric_literal(&mut self, value: &str, value_type: &Type, span: Span) {
        let valid = match value_type {
            Type::I32 => value.parse::<i32>().is_ok(),
            Type::I64 => value.parse::<i64>().is_ok(),
            Type::U32 => value.parse::<u32>().is_ok(),
            Type::U64 => value.parse::<u64>().is_ok(),
            Type::F32 => value.parse::<f32>().is_ok(),
            Type::F64 => value.parse::<f64>().is_ok(),
            _ => true,
        };
        if !valid {
            self.error(
                format!("numeric literal {value} is outside the range of {value_type}"),
                span,
            );
        }
    }

    fn expect_type(&mut self, expected: Type, actual: Type, span: Span, context: &str) {
        if expected != actual && expected != Type::Error && actual != Type::Error {
            self.error(
                format!("{context} expects {expected}, found {actual}"),
                span,
            );
        }
    }

    fn insert_binding(&mut self, name: String, binding: Binding, span: Span) {
        let duplicate = self
            .scopes
            .last()
            .is_some_and(|scope| scope.contains_key(&name));
        if duplicate {
            self.error(format!("{name} is already declared in this scope"), span);
            return;
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    fn lookup_binding(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.diagnostics.push(Diagnostic::new(message, span));
    }
}

fn path_name(path: &Path) -> String {
    path.segments.join("::")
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
    use otya_syntax::parse;

    fn checked(source: &str) -> Result<(), Vec<Diagnostic>> {
        let program = parse(source).expect("test source should parse");
        check(&program)
    }

    #[test]
    fn accepts_documented_hello_program() {
        assert!(checked(
            "module hello; use std::io; fn main() { io::println(\"Hello from Otya!\"); }"
        )
        .is_ok());
    }

    #[test]
    fn infers_and_checks_variables_and_functions() {
        assert!(checked(
            "fn add(left: I32, right: I32) -> I32 { return left + right; } fn main() { let answer: I32 = add(20, 22); }"
        ).is_ok());
    }

    #[test]
    fn rejects_unknown_variables() {
        let errors = checked("fn main() { print(value); }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("unknown variable value")));
    }

    #[test]
    fn rejects_assignment_to_immutable_binding() {
        let errors = checked("fn main() { let value = 1; value = 2; }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("immutable binding")));
    }

    #[test]
    fn requires_io_import_for_printing() {
        let errors = checked("fn main() { io::println(\"hello\"); }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("requires use std::io")));
    }

    #[test]
    fn rejects_wrong_argument_types() {
        let errors = checked("use std::io; fn main() { io::println(42); }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("expects Text")));
    }

    #[test]
    fn rejects_non_boolean_conditions() {
        let errors = checked("fn main() { if 1 { return; } }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("if condition expects Bool")));
    }

    #[test]
    fn requires_non_unit_functions_to_return_on_every_path() {
        let errors = checked("fn value(flag: Bool) -> I32 { if flag { return 1; } }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("must return I32 on every path")));
    }

    #[test]
    fn accepts_functions_that_return_on_both_if_branches() {
        assert!(checked(
            "fn value(flag: Bool) -> I32 { if flag { return 1; } else { return 2; } } fn main() {}"
        )
        .is_ok());
    }

    #[test]
    fn rejects_type_mismatch_in_binding_annotation() {
        let errors = checked("fn main() { let enabled: Bool = 1; }").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("binding value expects Bool")));
    }

    #[test]
    fn rejects_type_mismatch_in_return_value() {
        let errors = checked("fn answer() -> I32 { return true; } fn main() {}").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("return value expects I32")));
    }

    #[test]
    fn rejects_duplicate_functions() {
        let errors = checked("fn main() {} fn main() {}").unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.message.contains("declared more than once")));
    }
}

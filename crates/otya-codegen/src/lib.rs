#![forbid(unsafe_code)]

//! Initial WebAssembly code generator for the checked Otya language subset.
//!
//! Text values are represented as (pointer, byte-length) pairs in linear
//! memory. The generated module imports only the versioned Otya stdout host
//! calls and exports its parameterless main entry point.

use std::collections::HashMap;

use otya_semantics::check;
use otya_syntax::{
    BinaryOperator, Block, Diagnostic, Expression, Function, Path, Program, Span, Statement,
    UnaryOperator,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ValueType {
    I32,
    I64,
    U32,
    U64,
    F32,
    F64,
    Bool,
    Text,
    Unit,
}

impl ValueType {
    fn stack_types(&self) -> &'static [&'static str] {
        match self {
            Self::I32 | Self::U32 | Self::Bool => &["i32"],
            Self::I64 | Self::U64 => &["i64"],
            Self::F32 => &["f32"],
            Self::F64 => &["f64"],
            Self::Text => &["i32", "i32"],
            Self::Unit => &[],
        }
    }

    fn is_integer(&self) -> bool {
        matches!(self, Self::I32 | Self::I64 | Self::U32 | Self::U64)
    }

    fn is_numeric(&self) -> bool {
        self.is_integer() || matches!(self, Self::F32 | Self::F64)
    }

    fn wasm_prefix(&self) -> Option<&'static str> {
        match self {
            Self::I32 | Self::U32 | Self::Bool => Some("i32"),
            Self::I64 | Self::U64 => Some("i64"),
            Self::F32 => Some("f32"),
            Self::F64 => Some("f64"),
            Self::Text | Self::Unit => None,
        }
    }
}

#[derive(Clone, Debug)]
struct FunctionSignature {
    id: usize,
    parameters: Vec<(String, ValueType)>,
    result: ValueType,
}

#[derive(Clone, Debug)]
struct Slot {
    value_type: ValueType,
    names: Vec<String>,
}

impl Slot {
    fn new(base_name: String, value_type: ValueType) -> Self {
        let names = if value_type == ValueType::Text {
            vec![format!("{base_name}_ptr"), format!("{base_name}_len")]
        } else if value_type == ValueType::Unit {
            Vec::new()
        } else {
            vec![base_name]
        };
        Self { value_type, names }
    }
}

#[derive(Clone, Debug)]
struct Literal {
    offset: usize,
    length: usize,
}

struct ModuleGenerator<'a> {
    program: &'a Program,
    signatures: HashMap<String, FunctionSignature>,
    literals: HashMap<String, Literal>,
    literal_order: Vec<(String, Literal)>,
    next_data_offset: usize,
}

impl<'a> ModuleGenerator<'a> {
    fn new(program: &'a Program) -> Self {
        let signatures = program
            .functions
            .iter()
            .enumerate()
            .map(|(id, function)| {
                let parameters = function
                    .parameters
                    .iter()
                    .map(|parameter| {
                        (
                            parameter.name.clone(),
                            type_from_path(&parameter.value_type),
                        )
                    })
                    .collect();
                let result = function
                    .return_type
                    .as_ref()
                    .map(type_from_path)
                    .unwrap_or(ValueType::Unit);
                (
                    function.name.clone(),
                    FunctionSignature {
                        id,
                        parameters,
                        result,
                    },
                )
            })
            .collect();

        Self {
            program,
            signatures,
            literals: HashMap::new(),
            literal_order: Vec::new(),
            next_data_offset: 0,
        }
    }

    fn generate(mut self) -> Result<String, Vec<Diagnostic>> {
        if !self.signatures.contains_key("main") {
            return Err(vec![Diagnostic::new(
                "an executable Otya program must declare fn main()",
                Span::default(),
            )]);
        }

        self.collect_literals();
        if self.next_data_offset > 65_536 {
            return Err(vec![Diagnostic::new(
                "static text literals exceed the initial 64 KiB WebAssembly memory",
                Span::default(),
            )]);
        }

        let mut output = String::from(
            "(module\n\
             (import \"otya\" \"print\" (func $otya_print (param i32 i32)))\n\
             (import \"otya\" \"println\" (func $otya_println (param i32 i32)))\n\
             (memory (export \"memory\") 1)\n",
        );

        for (value, literal) in &self.literal_order {
            output.push_str(&format!(
                "  (data (i32.const {}) \"{}\")\n",
                literal.offset,
                wat_escape(value.as_bytes())
            ));
        }

        for function in &self.program.functions {
            let signature = self.signatures[&function.name].clone();
            let generated =
                FunctionGenerator::new(function, &signature, &self.signatures, &self.literals)
                    .generate()?;
            output.push_str(&generated);
        }

        let main_id = self.signatures["main"].id;
        output.push_str(&format!("  (export \"main\" (func $f{main_id}))\n"));
        output.push_str(")\n");
        Ok(output)
    }

    fn collect_literals(&mut self) {
        for function in &self.program.functions {
            collect_block_literals(
                &function.body,
                &mut self.literals,
                &mut self.literal_order,
                &mut self.next_data_offset,
            );
        }
    }
}

/// Produce the textual WebAssembly representation of a checked Otya program.
pub fn emit_wat(program: &Program) -> Result<String, Vec<Diagnostic>> {
    check(program)?;
    ModuleGenerator::new(program).generate()
}

/// Compile a checked Otya program to a standard WebAssembly binary module.
pub fn compile(program: &Program) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let wat = emit_wat(program)?;
    wat::parse_str(&wat).map_err(|error| {
        vec![Diagnostic::new(
            format!("generated WebAssembly is invalid: {error}"),
            Span::default(),
        )]
    })
}

fn type_from_path(path: &Path) -> ValueType {
    match path.segments.first().map(String::as_str) {
        Some("I32") => ValueType::I32,
        Some("I64") => ValueType::I64,
        Some("U32") => ValueType::U32,
        Some("U64") => ValueType::U64,
        Some("F32") => ValueType::F32,
        Some("F64") => ValueType::F64,
        Some("Bool") => ValueType::Bool,
        Some("Text") => ValueType::Text,
        _ => ValueType::Unit,
    }
}

fn collect_block_literals(
    block: &Block,
    literals: &mut HashMap<String, Literal>,
    order: &mut Vec<(String, Literal)>,
    next_offset: &mut usize,
) {
    for statement in &block.statements {
        match statement {
            Statement::Let { value, .. }
            | Statement::Assignment { value, .. }
            | Statement::Expression { value, .. } => {
                collect_expression_literals(value, literals, order, next_offset);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    collect_expression_literals(value, literals, order, next_offset);
                }
            }
            Statement::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                collect_expression_literals(condition, literals, order, next_offset);
                collect_block_literals(then_branch, literals, order, next_offset);
                if let Some(branch) = else_branch {
                    collect_statement_literals(branch, literals, order, next_offset);
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                collect_expression_literals(condition, literals, order, next_offset);
                collect_block_literals(body, literals, order, next_offset);
            }
            Statement::Block(block) => {
                collect_block_literals(block, literals, order, next_offset);
            }
        }
    }
}

fn collect_statement_literals(
    statement: &Statement,
    literals: &mut HashMap<String, Literal>,
    order: &mut Vec<(String, Literal)>,
    next_offset: &mut usize,
) {
    match statement {
        Statement::Block(block) => {
            collect_block_literals(block, literals, order, next_offset);
        }
        Statement::If {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            collect_expression_literals(condition, literals, order, next_offset);
            collect_block_literals(then_branch, literals, order, next_offset);
            if let Some(branch) = else_branch {
                collect_statement_literals(branch, literals, order, next_offset);
            }
        }
        Statement::While {
            condition, body, ..
        } => {
            collect_expression_literals(condition, literals, order, next_offset);
            collect_block_literals(body, literals, order, next_offset);
        }
        Statement::Let { value, .. }
        | Statement::Assignment { value, .. }
        | Statement::Expression { value, .. } => {
            collect_expression_literals(value, literals, order, next_offset);
        }
        Statement::Return { value, .. } => {
            if let Some(value) = value {
                collect_expression_literals(value, literals, order, next_offset);
            }
        }
    }
}

fn collect_expression_literals(
    expression: &Expression,
    literals: &mut HashMap<String, Literal>,
    order: &mut Vec<(String, Literal)>,
    next_offset: &mut usize,
) {
    match expression {
        Expression::Text(value, _) => {
            if !literals.contains_key(value) {
                let literal = Literal {
                    offset: *next_offset,
                    length: value.len(),
                };
                *next_offset += value.len();
                literals.insert(value.clone(), literal.clone());
                order.push((value.clone(), literal));
            }
        }
        Expression::Call {
            callee, arguments, ..
        } => {
            collect_expression_literals(callee, literals, order, next_offset);
            for argument in arguments {
                collect_expression_literals(argument, literals, order, next_offset);
            }
        }
        Expression::Unary { operand, .. } => {
            collect_expression_literals(operand, literals, order, next_offset);
        }
        Expression::Binary { left, right, .. } => {
            collect_expression_literals(left, literals, order, next_offset);
            collect_expression_literals(right, literals, order, next_offset);
        }
        Expression::Name(_) | Expression::Number(_, _) | Expression::Bool(_, _) => {}
    }
}

fn wat_escape(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        output.push('\\');
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

struct LocalPlanner {
    parameter_scope: HashMap<String, Slot>,
    let_slots: HashMap<usize, Slot>,
    declarations: Vec<String>,
    scopes: Vec<HashMap<String, Slot>>,
    next_local: usize,
}

impl LocalPlanner {
    fn new(
        function: &Function,
        signature: &FunctionSignature,
        signatures: &HashMap<String, FunctionSignature>,
    ) -> Self {
        let mut parameter_scope = HashMap::new();
        let mut parameter_wat = Vec::new();

        for (index, (name, value_type)) in signature.parameters.iter().enumerate() {
            let slot = Slot::new(format!("$p{index}"), value_type.clone());
            for (slot_name, wasm_type) in slot.names.iter().zip(value_type.stack_types()) {
                parameter_wat.push(format!("(param {slot_name} {wasm_type})"));
            }
            parameter_scope.insert(name.clone(), slot);
        }

        let mut planner = Self {
            parameter_scope: parameter_scope.clone(),
            let_slots: HashMap::new(),
            declarations: Vec::new(),
            scopes: vec![parameter_scope],
            next_local: 0,
        };

        planner.scan_block(&function.body, false, signatures);
        planner.declarations.splice(0..0, parameter_wat);
        planner
    }

    fn scan_block(
        &mut self,
        block: &Block,
        create_scope: bool,
        signatures: &HashMap<String, FunctionSignature>,
    ) {
        if create_scope {
            self.scopes.push(HashMap::new());
        }

        for statement in &block.statements {
            self.scan_statement(statement, signatures);
        }

        if create_scope {
            self.scopes.pop();
        }
    }

    fn scan_statement(
        &mut self,
        statement: &Statement,
        signatures: &HashMap<String, FunctionSignature>,
    ) {
        match statement {
            Statement::Let {
                name,
                value_type,
                value,
                span,
                ..
            } => {
                let inferred = value_type
                    .as_ref()
                    .map(type_from_path)
                    .unwrap_or_else(|| infer_expression_type(value, &self.scopes, signatures));
                let slot = self.allocate_slot(inferred);
                self.let_slots.insert(span.start, slot.clone());
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), slot);
                }
            }
            Statement::If {
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_block(then_branch, true, signatures);
                if let Some(branch) = else_branch {
                    self.scan_statement(branch, signatures);
                }
            }
            Statement::While { body, .. } => {
                self.scan_block(body, true, signatures);
            }
            Statement::Block(block) => {
                self.scan_block(block, true, signatures);
            }
            Statement::Assignment { .. }
            | Statement::Return { .. }
            | Statement::Expression { .. } => {}
        }
    }

    fn allocate_slot(&mut self, value_type: ValueType) -> Slot {
        let base = format!("$v{}", self.next_local);
        self.next_local += 1;
        let slot = Slot::new(base, value_type.clone());

        for (name, wasm_type) in slot.names.iter().zip(value_type.stack_types()) {
            self.declarations
                .push(format!("(local {name} {wasm_type})"));
        }
        slot
    }
}

fn infer_expression_type(
    expression: &Expression,
    scopes: &[HashMap<String, Slot>],
    signatures: &HashMap<String, FunctionSignature>,
) -> ValueType {
    match expression {
        Expression::Number(value, _) => {
            if value.contains('.') {
                ValueType::F64
            } else {
                ValueType::I32
            }
        }
        Expression::Text(_, _) => ValueType::Text,
        Expression::Bool(_, _) => ValueType::Bool,
        Expression::Name(path) if path.segments.len() == 1 => scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&path.segments[0]))
            .map(|slot| slot.value_type.clone())
            .unwrap_or(ValueType::Unit),
        Expression::Call { callee, .. } => {
            let Expression::Name(path) = callee.as_ref() else {
                return ValueType::Unit;
            };
            if is_print_path(path) {
                ValueType::Unit
            } else if path.segments.len() == 1 {
                signatures
                    .get(&path.segments[0])
                    .map(|signature| signature.result.clone())
                    .unwrap_or(ValueType::Unit)
            } else {
                ValueType::Unit
            }
        }
        Expression::Unary {
            operator, operand, ..
        } => match operator {
            UnaryOperator::Not => ValueType::Bool,
            UnaryOperator::Negate => infer_expression_type(operand, scopes, signatures),
        },
        Expression::Binary { left, operator, .. } => match operator {
            BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual
            | BinaryOperator::And
            | BinaryOperator::Or => ValueType::Bool,
            _ => infer_expression_type(left, scopes, signatures),
        },
        Expression::Name(_) => ValueType::Unit,
    }
}

struct FunctionGenerator<'a> {
    function: &'a Function,
    signature: &'a FunctionSignature,
    signatures: &'a HashMap<String, FunctionSignature>,
    literals: &'a HashMap<String, Literal>,
    planner: LocalPlanner,
    scopes: Vec<HashMap<String, Slot>>,
    next_label: usize,
}

impl<'a> FunctionGenerator<'a> {
    fn new(
        function: &'a Function,
        signature: &'a FunctionSignature,
        signatures: &'a HashMap<String, FunctionSignature>,
        literals: &'a HashMap<String, Literal>,
    ) -> Self {
        let planner = LocalPlanner::new(function, signature, signatures);
        Self {
            function,
            signature,
            signatures,
            literals,
            scopes: vec![planner.parameter_scope.clone()],
            planner,
            next_label: 0,
        }
    }

    fn generate(mut self) -> Result<String, Vec<Diagnostic>> {
        let body = self.compile_block(&self.function.body, false)?;
        let mut result_types = String::new();
        for wasm_type in self.signature.result.stack_types() {
            result_types.push_str(&format!(" (result {wasm_type})"));
        }
        let locals = self.planner.declarations.join(" ");
        let mut output = format!("  (func $f{} ", self.signature.id);
        output.push_str(&result_types);
        if !locals.is_empty() {
            output.push(' ');
            output.push_str(&locals);
        }
        output.push('\n');
        output.push_str(&indent(&body, 4));
        output.push_str("\n  )\n");
        Ok(output)
    }

    fn compile_block(
        &mut self,
        block: &Block,
        create_scope: bool,
    ) -> Result<String, Vec<Diagnostic>> {
        if create_scope {
            self.scopes.push(HashMap::new());
        }

        let mut instructions = Vec::new();
        for statement in &block.statements {
            instructions.push(self.compile_statement(statement)?);
        }

        if create_scope {
            self.scopes.pop();
        }
        Ok(instructions
            .into_iter()
            .filter(|instruction| !instruction.is_empty())
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn compile_statement(&mut self, statement: &Statement) -> Result<String, Vec<Diagnostic>> {
        match statement {
            Statement::Let {
                name, value, span, ..
            } => {
                let Some(slot) = self.planner.let_slots.get(&span.start).cloned() else {
                    return Err(
                        self.error("internal compiler error: local slot was not planned", *span)
                    );
                };
                let expression = self.compile_expression(value)?;
                let store = local_set(&slot);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), slot);
                }
                Ok(join_instructions([expression, store]))
            }
            Statement::Assignment { target, value, .. } => {
                let Some(name) = target.segments.first() else {
                    return Err(self.error("invalid assignment target", target.span));
                };
                let Some(slot) = self.lookup_slot(name).cloned() else {
                    return Err(self.error("assignment target has no local slot", target.span));
                };
                let expression = self.compile_expression(value)?;
                Ok(join_instructions([expression, local_set(&slot)]))
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    let expression = self.compile_expression(value)?;
                    Ok(join_instructions([expression, "return".to_string()]))
                } else {
                    Ok("return".to_string())
                }
            }
            Statement::Expression { value, .. } => {
                let expression = self.compile_expression(value)?;
                let value_type = self.expression_type(value);
                let drops = value_type
                    .stack_types()
                    .iter()
                    .map(|_| "drop".to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(join_instructions([expression, drops]))
            }
            Statement::Block(block) => self.compile_block(block, true),
            Statement::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let condition = self.compile_expression(condition)?;
                let then_code = self.compile_block(then_branch, true)?;
                let mut output = format!("(if\n  (then\n{}\n  )", indent(&then_code, 4));

                if let Some(else_branch) = else_branch {
                    let else_code = self.compile_statement(else_branch)?;
                    output.push_str(&format!("\n  (else\n{}\n  )", indent(&else_code, 4)));
                }
                output.push_str("\n)");
                Ok(join_instructions([condition, output]))
            }
            Statement::While {
                condition, body, ..
            } => {
                let label = self.next_label;
                self.next_label += 1;
                let condition_code = self.compile_expression(condition)?;
                let body_code = self.compile_block(body, true)?;
                Ok(format!(
                    "(block $break{label}\n  (loop $loop{label}\n{}\n    (i32.eqz)\n    (br_if $break{label})\n{}\n    (br $loop{label})\n  )\n)",
                    indent(&condition_code, 4),
                    indent(&body_code, 4)
                ))
            }
        }
    }

    fn compile_expression(&mut self, expression: &Expression) -> Result<String, Vec<Diagnostic>> {
        match expression {
            Expression::Name(path) => {
                let Some(name) = path.segments.first() else {
                    return Err(self.error("empty value path", path.span));
                };
                if path.segments.len() != 1 {
                    return Err(self.error("unsupported value path", path.span));
                }
                let Some(slot) = self.lookup_slot(name).cloned() else {
                    return Err(self.error("value has no local slot", path.span));
                };
                Ok(local_get(&slot))
            }
            Expression::Number(value, span) => {
                let value_type = self.expression_type(expression);
                let prefix = value_type
                    .wasm_prefix()
                    .ok_or_else(|| self.error("unsupported numeric literal type", *span))?;
                Ok(format!("({prefix}.const {value})"))
            }
            Expression::Text(value, span) => {
                let Some(literal) = self.literals.get(value) else {
                    return Err(self.error("text literal was not placed in module memory", *span));
                };
                Ok(format!(
                    "(i32.const {})\n(i32.const {})",
                    literal.offset, literal.length
                ))
            }
            Expression::Bool(value, _) => Ok(format!("(i32.const {})", if *value { 1 } else { 0 })),
            Expression::Call {
                callee,
                arguments,
                span,
            } => self.compile_call(callee, arguments, *span),
            Expression::Unary {
                operator,
                operand,
                span,
            } => {
                let operand_type = self.expression_type(operand);
                let prefix = operand_type
                    .wasm_prefix()
                    .ok_or_else(|| self.error("unsupported unary operand type", *span))?;
                let operand_code = self.compile_expression(operand)?;
                match operator {
                    UnaryOperator::Not => {
                        Ok(join_instructions([operand_code, "(i32.eqz)".to_string()]))
                    }
                    UnaryOperator::Negate => {
                        let zero = if prefix == "f32" || prefix == "f64" {
                            format!("({prefix}.const 0.0)")
                        } else {
                            format!("({prefix}.const 0)")
                        };
                        let subtraction = format!("({prefix}.sub)");
                        Ok(join_instructions([zero, operand_code, subtraction]))
                    }
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
                span,
            } => self.compile_binary(left, *operator, right, *span),
        }
    }

    fn compile_call(
        &mut self,
        callee: &Expression,
        arguments: &[Expression],
        span: Span,
    ) -> Result<String, Vec<Diagnostic>> {
        let Expression::Name(path) = callee else {
            return Err(self.error("only named functions can be called by the compiler", span));
        };

        if is_print_path(path) {
            if arguments.len() != 1 {
                return Err(self.error("the Otya output interface expects one Text argument", span));
            }
            let argument = self.compile_expression(&arguments[0])?;
            let function = if path.segments.last().map(String::as_str) == Some("println") {
                "$otya_println"
            } else {
                "$otya_print"
            };
            return Ok(join_instructions([argument, format!("(call {function})")]));
        }

        if path.segments.len() != 1 {
            return Err(self.error("unsupported function path", path.span));
        }
        let name = &path.segments[0];
        let Some(signature) = self.signatures.get(name) else {
            return Err(self.error("function signature not found", path.span));
        };
        if arguments.len() != signature.parameters.len() {
            return Err(self.error("function argument count changed after type checking", span));
        }

        let mut output = Vec::new();
        for argument in arguments {
            output.push(self.compile_expression(argument)?);
        }
        output.push(format!("(call $f{})", signature.id));
        Ok(output.join("\n"))
    }

    fn compile_binary(
        &mut self,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
        span: Span,
    ) -> Result<String, Vec<Diagnostic>> {
        if operator == BinaryOperator::And || operator == BinaryOperator::Or {
            let left_code = self.compile_expression(left)?;
            let right_code = self.compile_expression(right)?;
            let (then_code, else_code) = if operator == BinaryOperator::And {
                (right_code, "(i32.const 0)".to_string())
            } else {
                ("(i32.const 1)".to_string(), right_code)
            };
            return Ok(join_instructions([
                left_code,
                format!(
                    "(if (result i32)\n  (then\n{}\n  )\n  (else\n{}\n  )\n)",
                    indent(&then_code, 4),
                    indent(&else_code, 4)
                ),
            ]));
        }

        let value_type = self.expression_type(left);
        if value_type == ValueType::Text {
            return Err(self.error(
                "Text comparisons are not in the initial code-generation subset",
                span,
            ));
        }
        let prefix = value_type
            .wasm_prefix()
            .ok_or_else(|| self.error("unsupported binary operand type", span))?;
        let left_code = self.compile_expression(left)?;
        let right_code = self.compile_expression(right)?;
        let instruction = binary_instruction(operator, &value_type)
            .ok_or_else(|| self.error("unsupported binary operator for this type", span))?;

        Ok(join_instructions([
            left_code,
            right_code,
            format!("({prefix}.{instruction})"),
        ]))
    }

    fn expression_type(&self, expression: &Expression) -> ValueType {
        infer_expression_type(expression, &self.scopes, self.signatures)
    }

    fn lookup_slot(&self, name: &str) -> Option<&Slot> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn error(&self, message: impl Into<String>, span: Span) -> Vec<Diagnostic> {
        vec![Diagnostic::new(message, span)]
    }
}

fn binary_instruction(operator: BinaryOperator, value_type: &ValueType) -> Option<&'static str> {
    use BinaryOperator as Op;
    use ValueType as Ty;

    let prefix = value_type.wasm_prefix()?;
    let unsigned = matches!(value_type, Ty::U32 | Ty::U64);

    match operator {
        Op::Add => Some(match prefix {
            "i32" => "add",
            "i64" => "add",
            "f32" => "add",
            "f64" => "add",
            _ => return None,
        }),
        Op::Subtract => Some("sub"),
        Op::Multiply => Some("mul"),
        Op::Divide => Some(match prefix {
            "i32" if unsigned => "div_u",
            "i32" => "div_s",
            "i64" if unsigned => "div_u",
            "i64" => "div_s",
            "f32" => "div",
            "f64" => "div",
            _ => return None,
        }),
        Op::Equal => Some("eq"),
        Op::NotEqual => Some("ne"),
        Op::Less => Some(if prefix.starts_with('f') {
            "lt"
        } else if unsigned {
            "lt_u"
        } else {
            "lt_s"
        }),
        Op::LessEqual => Some(if prefix.starts_with('f') {
            "le"
        } else if unsigned {
            "le_u"
        } else {
            "le_s"
        }),
        Op::Greater => Some(if prefix.starts_with('f') {
            "gt"
        } else if unsigned {
            "gt_u"
        } else {
            "gt_s"
        }),
        Op::GreaterEqual => Some(if prefix.starts_with('f') {
            "ge"
        } else if unsigned {
            "ge_u"
        } else {
            "ge_s"
        }),
        Op::And | Op::Or => None,
    }
}

fn local_get(slot: &Slot) -> String {
    slot.names
        .iter()
        .map(|name| format!("(local.get {name})"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn local_set(slot: &Slot) -> String {
    if slot.value_type == ValueType::Text && slot.names.len() == 2 {
        format!(
            "(local.set {})\n(local.set {})",
            slot.names[1], slot.names[0]
        )
    } else {
        slot.names
            .first()
            .map(|name| format!("(local.set {name})"))
            .unwrap_or_default()
    }
}

fn is_print_path(path: &Path) -> bool {
    let Some(last) = path.segments.last().map(String::as_str) else {
        return false;
    };
    (last == "print" || last == "println")
        && (path.segments.len() == 2 && path.segments[0] == "io"
            || path.segments.len() == 3 && path.segments[0] == "std" && path.segments[1] == "io")
}

fn join_instructions(parts: impl IntoIterator<Item = String>) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn indent(source: &str, spaces: usize) -> String {
    let prefix = " ".repeat(spaces);
    source
        .lines()
        .map(|line| format!("{prefix}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use otya_syntax::parse;

    fn compile_source(source: &str) -> Vec<u8> {
        let program = parse(source).expect("test source should parse");
        compile(&program).expect("test source should compile")
    }

    #[test]
    fn compiles_the_documented_hello_program_to_wasm() {
        let wasm = compile_source(
            r#"module hello;
use std::io;
fn main() {
    io::println("Hello from Otya!");
}"#,
        );
        assert_eq!(&wasm[..4], b"\0asm");
    }

    #[test]
    fn compiles_local_variables_arithmetic_and_function_calls() {
        let wasm = compile_source(
            "fn add(left: I32, right: I32) -> I32 { return left + right; } fn main() { let answer: I32 = add(20, 22); }",
        );
        assert_eq!(&wasm[..4], b"\0asm");
    }

    #[test]
    fn compiles_text_locals_and_print_calls() {
        let wasm = compile_source(
            "use std::io; fn main() { let message: Text = \"Otya\"; io::println(message); }",
        );
        assert_eq!(&wasm[..4], b"\0asm");
    }

    #[test]
    fn rejects_text_comparison_until_its_runtime_representation_is_defined() {
        let program =
            parse("fn main() { let a: Text = \"x\"; let b: Text = \"y\"; let same = a == b; }")
                .expect("test source should parse");
        let error = compile(&program).expect_err("Text comparison is not code-generated yet");
        assert!(error[0].message.contains("Text comparisons"));
    }

    #[test]
    fn requires_an_entry_function() {
        let program = parse("fn helper() {}").expect("test source should parse");
        let error = compile(&program).expect_err("executable modules need main");
        assert!(error[0].message.contains("must declare fn main"));
    }
}

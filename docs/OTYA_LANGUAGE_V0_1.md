# Otya Language 0.1 — Native Language for the Otya Platform

**Status:** experimental Rust bootstrap compiler and minimal bytecode runner. The language specification remains a draft. This is the first executable slice, not a complete or production-ready language.

## What Otya is building

Otya is an independently installable, operator-controlled application and computing platform. It provides a common Engine, runtime, services, package system, APIs and developer tools so an individual or organisation can create and operate its own digital systems on infrastructure it controls.

Otya is not a replacement for Windows, Linux, macOS, Android or iOS. It does not replace a host kernel or device operating system.

Otya is also not intended to be a clone or drop-in replacement for Python, Rust, TypeScript, Java or other existing programming languages. Those languages remain useful and must be able to integrate with Otya through SDKs, APIs and adapters.

The `.ot` language is Otya's native way to describe and program applications, services, modules, automation and connected workflows that run on the Otya platform. It should be useful beyond one industry: business systems, finance, commerce, public services, developer tools, device-facing applications and general digital services can all be built on the same platform. Access to operating-system, network, storage, identity or provider capabilities must be explicit and granted by the operator.

## The language/runtime/toolchain boundary

- **Language:** defines source syntax, types, modules, functions, errors and program meaning.
- **Compiler:** checks .ot source and produces a versioned executable representation.
- **Runtime:** executes approved programs and asks the Engine host for explicitly granted capabilities.
- **Engine:** owns installation, lifecycle, permissions, service APIs, package verification, diagnostics and integration with the operator's infrastructure.
- **SDKs/adapters:** allow existing languages and provider services to work with Otya without being rewritten.

The Rust compiler is a bootstrap implementation. Rust is not the language Otya users must use.

## Implemented bootstrap subset

The current compiler is a small end-to-end proof that .ot source can be checked, compiled and executed locally. It currently supports:

- Multiple top-level functions, with one parameterless `fn main()` entry point.
- User-defined functions with explicitly typed `I32` / `I64` / `Int`, `Text` / `String` and `Bool` parameters.
- Function calls as statements or expressions, including forward calls and nested calls, with a separate local-variable frame per call.
- `Unit` functions and typed primitive return values (`I32` / `I64` / `Int`, `Text` / `String`, `Bool`).
- Return-value and argument type checking, with all reachable paths required to return a matching value from non-`Unit` functions.
- Local `let` bindings and explicit mutable `let mut` bindings, with lexical block scopes and variable shadowing in nested blocks.
- `if` / `else` conditional branches and `while` loops. Conditions must have type `Bool`.
- Inferred types or the limited annotations `I32`, `I64`, `Int`, `Text`, `String` and `Bool`. Integer aliases currently use a signed 64-bit runtime representation.
- Integer arithmetic: `+`, `-`, `*`, `/` and `%`.
- Comparisons: `==`, `!=`, `<`, `<=`, `>` and `>=`.
- Unary integer negation and boolean not.
- UTF-8 text literals with basic escapes.
- The built-in `io::println(...)` output operation.
- `return;` from `Unit` functions and `return expression;` from typed functions.
- Control-flow-aware bytecode verification that checks jump targets, stack depth across branches, and unreachable instructions.
- Bounded local execution with checked integer arithmetic.

The parser currently accepts optional `module` and `use` header statements, but does not resolve or link imported modules. `io::println` is a compiler-recognised built-in, not proof that a full standard-library or module system exists.

## Not implemented yet

The current subset does not implement multiple linked modules, real import resolution, structs, enums, generics, collections, async work, `break` / `continue`, a full error/result system, a stable public package format, WebAssembly code generation, Engine capability calls or a production sandbox.

The `.otbc` file uses the versioned `OTBC 3` internal development bytecode format. It is not a stable public package format. Structural bytecode verification is not a security sandbox and does not make arbitrary code safe. The current VM is a local development runner and has no privileged host APIs beyond writing its program output.

Do not use this prototype for untrusted code, payment processing, production customer data or security-critical workloads.

## Try the bootstrap compiler

From the repository root:

```sh
cargo run -p otya-engine-cli -- lang check examples/language/hello.ot
cargo run -p otya-engine-cli -- lang run examples/language/hello.ot
cargo run -p otya-engine-cli -- lang check examples/language/functions.ot
cargo run -p otya-engine-cli -- lang run examples/language/functions.ot
cargo run -p otya-engine-cli -- lang build examples/language/hello.ot
cargo run -p otya-engine-cli -- lang run examples/language/.otya/build/hello.otbc
```

The primary language interface is now part of the unified Otya CLI: `otya lang new`, `otya lang check`, `otya lang build`, `otya lang run` and `otya lang doctor`. The standalone `otya-lang` binary remains as a compatibility alias during migration; new projects and documentation should use `otya lang`.

Create and run a new project:

```sh
otya lang new my-app
cd my-app
otya lang check
otya lang run
otya lang build
```

From the source repository, the equivalent commands use `cargo run -p otya-engine-cli -- lang ...`.

## Next language milestones

1. Implement real module/import resolution, visibility rules and stable package metadata.
2. Expand the type system to structured data, collections, error/result values and generics with explicit compatibility rules.
3. Add a portable standard library and Engine capability bindings for storage, network, identity, files and provider APIs.
4. Improve source spans and diagnostics so type and name errors point to the exact source location.
5. Define the standard library as portable contracts; filesystem, network, identity, secrets and provider calls must go through Engine capabilities.
6. Select and validate the portable execution target. The current `.otbc` format is only a bootstrap aid; WebAssembly/WASI and a versioned Otya VM must be evaluated against portability, debugging, performance and isolation requirements.
7. Integrate builds, tests, packages and runtime launch into the Otya Engine lifecycle.
8. Consider self-hosting only after the language, compiler and compatibility rules are stable enough to compile the compiler itself reproducibly.

A feature is complete only when it is implemented, tested and its supported behaviour and security boundary are documented.

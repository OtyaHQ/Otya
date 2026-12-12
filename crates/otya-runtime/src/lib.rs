#![forbid(unsafe_code)]

//! Wasmtime host for Otya's initial WebAssembly module ABI.
//!
//! This development host intentionally exposes only bounded stdout output.
//! It does not grant filesystem, network, process, or device access.

use std::convert::TryFrom;
use std::io::{self, Write};

use wasmtime::{
    Caller, Config, Engine, Error, Extern, Linker, Module, Result, Store,
};
use wasmtime::anyhow::Context as _;
use wasmtime::error::Context as _;

/// Run a compiled Otya WebAssembly module with a deterministic fuel budget.
pub fn run(wasm: &[u8], fuel: u64) -> Result<()> {
    let mut config = Config::new();
    config.consume_fuel(true);

    let engine = Engine::new(&config).context("could not initialize the WebAssembly engine")?;
    let module = Module::new(&engine, wasm).context("invalid WebAssembly module")?;

    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(
            "otya",
            "print",
            |mut caller: Caller<'_, ()>, pointer: i32, length: i32| {
                write_guest_output(caller, pointer, length, false)
            },
        )
        .context("could not register the Otya print interface")?;
    linker
        .func_wrap(
            "otya",
            "println",
            |mut caller: Caller<'_, ()>, pointer: i32, length: i32| {
                write_guest_output(caller, pointer, length, true)
            },
        )
        .context("could not register the Otya println interface")?;

    let mut store = Store::new(&engine, ());
    store
        .set_fuel(fuel)
        .context("could not set the WebAssembly instruction budget")?;

    let instance = linker
        .instantiate(&mut store, &module)
        .context("could not instantiate the Otya module")?;

    let entry = instance
        .get_typed_func::<(), ()>(&mut store, "main")
        .context("Otya module must export a parameterless main function returning Unit")?;

    entry
        .call(&mut store, ())
        .context("Otya program trapped or exhausted its instruction budget")?;

    Ok(())
}

fn write_guest_output(
    mut caller: Caller<'_, ()>,
    pointer: i32,
    length: i32,
    newline: bool,
) -> Result<()> {
    let start =
        usize::try_from(pointer).map_err(|_| Error::msg("negative guest memory address"))?;
    let size = usize::try_from(length).map_err(|_| Error::msg("negative guest output length"))?;
    let end = start
        .checked_add(size)
        .ok_or_else(|| Error::msg("guest output range overflowed"))?;

    let memory = caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| Error::msg("Otya module did not export linear memory"))?;

    let bytes = memory
        .data(&caller)
        .get(start..end)
        .ok_or_else(|| Error::msg("guest output exceeded its linear memory"))?
        .to_vec();

    let mut stdout = io::stdout().lock();
    stdout
        .write_all(&bytes)
        .context("could not write Otya output")?;
    if newline {
        stdout.write_all(b"\n").context("could not write newline")?;
    }
    stdout.flush().context("could not flush Otya output")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_webassembly_before_running() {
        let error = run(b"not wasm", 1000).expect_err("invalid bytes must be rejected");
        assert!(error.to_string().contains("invalid WebAssembly module"));
    }

    #[test]
    fn rejects_module_without_main_export() {
        let wasm = wat::parse_str("(module)").expect("test WAT should compile");
        let error = run(&wasm, 1000).expect_err("module without main must fail");
        assert!(error
            .to_string()
            .contains("export a parameterless main function"));
    }
}

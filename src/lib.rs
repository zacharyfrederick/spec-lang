pub mod ast;
pub mod check;
pub mod codegen;
pub mod lexer;
pub mod loader;
pub mod parser;

use std::path::Path;

use check::Diagnostic;
use loader::LoadedPackage;

pub fn check_source(src: &str) -> Result<LoadedPackage, Vec<String>> {
    let pkg = loader::load_from_source(src, None)?;
    check::check_package(&pkg).map_err(|diags: Vec<Diagnostic>| {
        diags.into_iter().map(|d| d.to_string()).collect::<Vec<_>>()
    })?;
    Ok(pkg)
}

pub fn check_file(path: &Path) -> Result<LoadedPackage, Vec<String>> {
    let pkg = loader::load_from_file(path)?;
    check::check_package(&pkg).map_err(|diags: Vec<Diagnostic>| {
        diags.into_iter().map(|d| d.to_string()).collect::<Vec<_>>()
    })?;
    Ok(pkg)
}

pub fn compile_to_rust(src: &str) -> Result<String, Vec<String>> {
    let pkg = check_source(src)?;
    Ok(codegen::generate_rust_package(&pkg))
}

pub fn compile_file_to_rust(path: &Path) -> Result<String, Vec<String>> {
    let pkg = check_file(path)?;
    Ok(codegen::generate_rust_package(&pkg))
}

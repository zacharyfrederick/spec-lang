pub mod ast;
pub mod check;
pub mod codegen;
pub mod codegen_python;
pub mod hash;
pub mod lexer;
pub mod loader;
pub mod parser;
pub mod verify;

use std::path::Path;

use check::Diagnostic;
use loader::LoadedPackage;
use verify::VerifyReport;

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

pub fn compile_to_python(src: &str) -> Result<String, Vec<String>> {
    let pkg = check_source(src)?;
    Ok(codegen_python::generate_python_package(&pkg))
}

pub fn compile_file_to_python(path: &Path) -> Result<String, Vec<String>> {
    let pkg = check_file(path)?;
    Ok(codegen_python::generate_python_package(&pkg))
}

pub fn verify_source(src: &str) -> Result<VerifyReport, Vec<String>> {
    let pkg = check_source(src)?;
    Ok(verify::verify_package(&pkg))
}

pub fn verify_file(path: &Path) -> Result<VerifyReport, Vec<String>> {
    let pkg = check_file(path)?;
    Ok(verify::verify_package(&pkg))
}

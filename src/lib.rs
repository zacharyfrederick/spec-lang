pub mod ast;
pub mod check;
pub mod codegen;
pub mod lexer;
pub mod parser;

use check::Diagnostic;

pub fn check_source(src: &str) -> Result<ast::SpecFile, Vec<String>> {
    let spec = parser::parse(src).map_err(|e| vec![e])?;
    check::check(&spec).map_err(|diags: Vec<Diagnostic>| {
        diags.into_iter().map(|d| d.to_string()).collect::<Vec<_>>()
    })?;
    Ok(spec)
}

pub fn compile_to_rust(src: &str) -> Result<String, Vec<String>> {
    let spec = check_source(src)?;
    Ok(codegen::generate_rust(&spec))
}

pub(super) fn shorten(original: &str) -> Result<String, String> {
    // -Oz targets machine code size. Its textual IR can grow, e.g. from attributes.
    let optimized = strip(&crate::toolchain::optimize_ir(original)?);
    let plain = strip(original);
    Ok(if optimized.len() <= plain.len() {
        optimized
    } else {
        plain
    })
}

fn strip(ir: &str) -> String {
    let mut output = String::with_capacity(ir.len());
    for line in ir.lines() {
        // LLVM quotes inside strings are hex escapes (\22). A semicolon
        // inside a string or quoted identifier is part of the program.
        let mut quoted = false;
        let end = line
            .bytes()
            .position(|c| {
                if c == b'"' {
                    quoted = !quoted;
                }
                c == b';' && !quoted
            })
            .unwrap_or(line.len());
        let code = line[..end].trim();
        if !code.is_empty() {
            output.push_str(code);
            output.push('\n');
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_semicolons_in_llvm_strings() {
        let ir = r#"; comment
  @"a;b" = constant [4 x i8] c"a\22;b" ; comment
bb:    ; preds = %entry
"#;
        assert_eq!(
            strip(ir),
            r#"@"a;b" = constant [4 x i8] c"a\22;b"
bb:
"#
        );
    }
}

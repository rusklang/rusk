//! Trusted native expression templates. Arguments refer to evaluated IR slots.
#[derive(Clone)]
pub(crate) enum Piece {
    Text(String),
    Argument(usize),
    Location,
}

#[derive(Clone)]
pub(crate) struct Template(Vec<Piece>);
impl Template {
    pub(crate) fn parse(text: &str, arity: usize) -> Result<Self, String> {
        let mut pieces = vec![];
        let mut rest = text;
        let mut literal = String::new();
        while let Some(at) = rest.find('$') {
            literal.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if let Some(tail) = rest.strip_prefix('$') {
                literal.push('$');
                rest = tail;
                continue;
            }
            if !literal.is_empty() {
                pieces.push(Piece::Text(std::mem::take(&mut literal)));
            }
            if let Some(tail) = rest.strip_prefix("loc") {
                pieces.push(Piece::Location);
                rest = tail;
                continue;
            }
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return Err("invalid native lowering reference".into());
            }
            let index = rest[..digits]
                .parse::<usize>()
                .map_err(|_| "invalid native lowering argument")?;
            if index >= arity {
                return Err("native lowering argument out of range".into());
            }
            pieces.push(Piece::Argument(index));
            rest = &rest[digits..];
        }
        literal.push_str(rest);
        if !literal.is_empty() {
            pieces.push(Piece::Text(literal));
        }
        Ok(Self(pieces))
    }

    pub(crate) fn render(&self, args: &[String], location: &str) -> String {
        self.render_values(args, location, &[])
    }

    /// Render slots whose only object operation is dereferencing as C++ lvalues.
    /// The caller has already checked scalar_reads for each selected argument.
    pub(crate) fn render_values(&self, args: &[String], location: &str, plain: &[bool]) -> String {
        let is_plain = |index: usize| plain.get(index) == Some(&true);
        let mut result = String::new();
        for (position, piece) in self.0.iter().enumerate() {
            match piece {
                Piece::Text(text) => {
                    let text = if matches!(self.0.get(position + 1), Some(Piece::Argument(i)) if is_plain(*i))
                    {
                        text.trim_end()
                            .strip_suffix('*')
                            .expect("scalar dereference")
                    } else {
                        text.as_str()
                    };
                    result.push_str(text);
                }
                Piece::Argument(index) if is_plain(*index) => {
                    result.push('(');
                    result.push_str(&args[*index]);
                    result.push(')');
                }
                Piece::Argument(index) => result.push_str(&args[*index]),
                Piece::Location => result.push_str(location),
            }
        }
        result
    }

    pub(crate) fn is_value_copy(&self) -> bool {
        matches!(self.0.as_slice(), [Piece::Text(prefix), Piece::Argument(0)] if prefix.trim() == "*")
    }

    /// Count argument references when each is an explicit unary dereference.
    /// Other template shapes may promote a temporary to a shared object.
    pub(crate) fn scalar_reads(&self, index: usize) -> Option<usize> {
        let mut reads = 0;
        for (position, piece) in self.0.iter().enumerate() {
            if !matches!(piece, Piece::Argument(argument) if *argument == index) {
                continue;
            }
            let Piece::Text(prefix) = self.0.get(position.checked_sub(1)?)? else {
                return None;
            };
            let before = prefix.trim_end().strip_suffix('*')?.trim_end();
            if let Some(Piece::Text(suffix)) = self.0.get(position + 1) {
                let suffix = suffix.trim_start();
                if [".", "[", "(", "->", "++", "--"]
                    .iter()
                    .any(|postfix| suffix.starts_with(postfix))
                {
                    return None;
                }
            }
            if (before.is_empty() && position != 1)
                || before.ends_with("++")
                || before.ends_with("--")
                || (before.ends_with(['<', '>']) && !matches!(before, "<" | ">" | "<<" | ">>"))
                || before
                    .chars()
                    .last()
                    .is_some_and(|c| !"([{=,:?~!+-*/%&|^<>".contains(c))
            {
                return None;
            }
            reads += 1;
        }
        Some(reads)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Lowering {
    pub scalar: Option<Template>,
    pub owned: Option<Template>,
    pub rooted: Option<Template>,
    pub borrowed: Option<Template>,
    pub assignment: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_use_explicit_evaluated_slots_and_preserve_literals() {
        let template = Template::parse("checked(*$0 + *$1, $loc) + $$cash", 2).unwrap();
        assert_eq!(
            template.render(&["left".into(), "right".into()], "call_site"),
            "checked(*left + *right, call_site) + $cash"
        );
        for text in ["$2", "$", "$missing", "$99999999999999999999999999999"] {
            assert!(Template::parse(text, 2).is_err());
        }
    }

    #[test]
    fn scalar_reads_distinguish_dereferences_from_object_uses() {
        let binary = Template::parse("(*$0 * *$1)", 2).unwrap();
        assert_eq!(binary.scalar_reads(0), Some(1));
        assert_eq!(binary.scalar_reads(1), Some(1));
        let unboxed = Template::parse("(*$0*$1)", 2).unwrap();
        assert_eq!(unboxed.scalar_reads(1), None);
        let mixed = Template::parse("pair(*$0, $0)", 1).unwrap();
        assert_eq!(mixed.scalar_reads(0), None);
    }

    #[test]
    fn plain_scalar_rendering_keeps_lvalues_and_other_indirections() {
        let template = Template::parse("compare(*$0, *$1, $loc)", 2).unwrap();
        assert_eq!(
            template.render_values(&["x".into(), "y".into()], "loc", &[true, false]),
            "compare((x), *y, loc)"
        );
        let postfix = Template::parse("*$0[0]", 1).unwrap();
        assert_eq!(postfix.scalar_reads(0), None);
    }
}

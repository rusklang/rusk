use super::*;

pub(super) fn check_new_binding(
    name: &ast::Lexeme,
    bindings: &HashMap<&str, LocalId>,
    sources: &SourceFiles,
) -> Result<(), String> {
    if bindings.contains_key(name.text.as_str()) {
        return Err(error(
            sources,
            name,
            format!("duplicate variable '{}'", name.text),
        ));
    }
    Ok(())
}

pub(super) fn declare<'ast>(
    name: &'ast ast::Lexeme,
    ty: Type,
    bindings: &mut HashMap<&'ast str, LocalId>,
    locals: &mut Vec<Type>,
    declared: &mut HashMap<&'ast str, Option<LocalId>>,
) -> LocalId {
    let destination = LocalId(locals.len());
    locals.push(ty);
    let name = name.text.as_str();
    declared.insert(name, bindings.insert(name, destination));
    destination
}

pub(super) fn resolve(
    name: &ast::Lexeme,
    bindings: &HashMap<&str, LocalId>,
    sources: &SourceFiles,
) -> Result<LocalId, String> {
    bindings
        .get(name.text.as_str())
        .copied()
        .ok_or_else(|| error(sources, name, format!("undefined variable '{}'", name.text)))
}

//! Resolve lexical type names and expand aliases before type checking.
use super::*;

// Concrete names introduced by alias expansion can have the same spelling as
// a template parameter. Keep them distinct until the template is matched or
// substituted.
pub(super) const CONCRETE_TYPE_PREFIX: &str = "__RuskConcreteType_";

pub(super) fn concrete_type_name(name: &str) -> &str {
    name.strip_prefix(CONCRETE_TYPE_PREFIX).unwrap_or(name)
}

#[derive(Clone, Default)]
pub(super) struct LocalTypes {
    bindings: BTreeMap<(scopes::ScopeId, String), String>,
    aliases: BTreeMap<scopes::ScopeId, BTreeMap<String, String>>,
    pub names: BTreeMap<String, Name>,
}

fn rewrite_type(
    text: &str,
    span: &Span,
    resolve: &mut impl FnMut(&str, bool) -> Result<String, String>,
) -> Result<String, String> {
    let Some((base, args)) = tuples::type_parts(text) else {
        return resolve(text, false);
    };
    let mut result = resolve(base, true)?;
    result.push('<');
    for (index, arg) in args.iter().enumerate() {
        let arg = rewrite_type(arg, span, resolve)?;
        if base == "__RuskReadonly" && args.len() == 1 && access_types::inner(&arg).is_some() {
            return Ok(arg);
        }
        if index != 0 {
            result.push(',');
        }
        result.push_str(&arg);
        if result.len() >= 16_384 {
            return Err(span.error("type expansion limit exceeded"));
        }
    }
    result.push('>');
    Ok(result)
}

fn alias_as_constructor(name: &str, span: &Span) -> String {
    span.error(format!("type alias '{name}' does not take type arguments"))
}

impl Compiler {
    pub(super) fn diagnostic_type(&self, text: &str) -> String {
        if let Some(base) = access_types::inner(text) {
            return format!("readonly {}", self.diagnostic_type(base));
        }
        let (base, args) =
            tuples::type_parts(text).map_or((text, None), |(base, args)| (base, Some(args)));
        let name = self.local_types.names.get(base);
        let mut result = name.map_or(base, |name| name.text.as_str()).to_string();
        if let Some(args) = args {
            result.push('<');
            result.push_str(
                &args
                    .iter()
                    .map(|arg| self.diagnostic_type(arg))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            result.push('>');
        }
        if let Some(name) = name {
            result.push_str(&format!(
                " (declared at {}:{}:{})",
                name.span.file, name.span.line, name.span.column
            ));
        }
        result
    }
    pub(super) fn declare_local_type_names(&mut self, statements: &[Stmt]) -> Result<(), String> {
        for statement in statements {
            let (Stmt::Struct(name, parameters, _) | Stmt::Enum(name, parameters, _)) = statement
            else {
                continue;
            };
            generics::parameters_valid(parameters)?;
            if name.text.starts_with("__Rusk") {
                return Err(name.span.error("reserved internal type name"));
            }
            if name.text == "Tuple" {
                return Err(name.span.error("reserved tuple type constructor"));
            }
            let key = (self.context.declaration_scope, name.text.clone());
            if self.local_types.bindings.contains_key(&key) {
                return Err(name.span.error(format!("duplicate type '{}'", name.text)));
            }
            let identity = format!("__RuskLocalType{}", self.local_types.names.len());
            self.local_types.bindings.insert(key, identity.clone());
            self.local_types
                .names
                .insert(identity.clone(), name.clone());
            self.type_declaration_scopes
                .insert(identity, self.context.declaration_scope);
        }
        Ok(())
    }

    pub(super) fn declare_type_aliases<'a>(
        &mut self,
        statements: impl IntoIterator<Item = &'a Stmt>,
    ) -> Result<(), String> {
        let scope = self.context.declaration_scope;
        let mut declarations = BTreeMap::new();
        for statement in statements {
            let Stmt::TypeAlias(name, target) = statement else {
                continue;
            };
            if name.text.starts_with("__Rusk") {
                return Err(name.span.error("reserved internal type name"));
            }
            if name.text == "Tuple" {
                return Err(name.span.error("reserved tuple type constructor"));
            }
            if self
                .local_types
                .bindings
                .contains_key(&(scope, name.text.clone()))
                || declarations.insert(name.text.as_str(), target).is_some()
            {
                return Err(name.span.error(format!("duplicate type '{}'", name.text)));
            }
        }
        if declarations.is_empty() {
            return Ok(());
        }
        let mut visiting = BTreeSet::new();
        let mut resolved = BTreeMap::new();
        for (name, target) in &declarations {
            self.expand_alias(name, target, &declarations, &mut visiting, &mut resolved)?;
        }
        self.local_types.aliases.insert(scope, resolved);
        Ok(())
    }

    fn expand_alias<'a>(
        &self,
        name: &'a str,
        target: &Name,
        declarations: &BTreeMap<&'a str, &Name>,
        visiting: &mut BTreeSet<&'a str>,
        resolved: &mut BTreeMap<String, String>,
    ) -> Result<String, String> {
        if let Some(ty) = resolved.get(name) {
            return Ok(ty.clone());
        }
        if !visiting.insert(name) {
            return Err(target.span.error(format!("cyclic type alias '{name}'")));
        }
        if visiting.len() > 128 {
            return Err(target.span.error("type alias expansion limit exceeded"));
        }
        let ty = rewrite_type(&target.text, &target.span, &mut |base, applied| {
            if let Some((&name, alias_target)) = declarations.get_key_value(base) {
                if applied {
                    return Err(alias_as_constructor(name, &target.span));
                }
                self.expand_alias(name, alias_target, declarations, visiting, resolved)
            } else {
                self.scoped_type_name(base, applied, self.context.declaration_scope, &target.span)
            }
        })?;
        visiting.remove(name);
        resolved.insert(name.into(), ty.clone());
        Ok(ty)
    }

    fn scoped_type_name(
        &self,
        name: &str,
        applied: bool,
        start: scopes::ScopeId,
        span: &Span,
    ) -> Result<String, String> {
        let mut scope = Some(start);
        while let Some(current) = scope {
            if let Some(ty) = self
                .local_types
                .aliases
                .get(&current)
                .and_then(|a| a.get(name))
            {
                return if applied {
                    Err(alias_as_constructor(name, span))
                } else {
                    Ok(ty.clone())
                };
            }
            if let Some(identity) = self.local_types.bindings.get(&(current, name.into())) {
                return Ok(identity.clone());
            }
            scope = self.declaration_scopes.parent(current);
        }
        Ok(name.into())
    }

    fn resolve_type_text(
        &self,
        text: &str,
        bound: &BTreeSet<String>,
        span: &Span,
        scope: scopes::ScopeId,
    ) -> Result<String, String> {
        rewrite_type(text, span, &mut |base, applied| {
            if bound.contains(base) {
                Ok(base.into())
            } else {
                let ty = self.scoped_type_name(base, applied, scope, span)?;
                if ty == base || bound.is_empty() {
                    return Ok(ty);
                }
                rewrite_type(&ty, span, &mut |name, _| {
                    Ok(if bound.contains(name) {
                        format!("{CONCRETE_TYPE_PREFIX}{name}")
                    } else {
                        name.into()
                    })
                })
            }
        })
    }

    pub(super) fn resolve_root_type_text(
        &self,
        text: &str,
        bound: &BTreeSet<String>,
        span: &Span,
    ) -> Result<String, String> {
        self.resolve_type_text(text, bound, span, scopes::ScopeId::ROOT)
    }

    pub(super) fn resolve_root_type_arguments(
        &self,
        text: &str,
        span: &Span,
    ) -> Result<String, String> {
        self.resolve_type_argument_text(text, &BTreeSet::new(), span, scopes::ScopeId::ROOT)
    }

    pub(super) fn resolve_local_type_text(
        &self,
        text: &str,
        span: &Span,
    ) -> Result<String, String> {
        self.resolve_type_text(text, &BTreeSet::new(), span, self.context.declaration_scope)
    }

    fn resolve_type_reference(
        &self,
        name: &mut Name,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        name.text = self.resolve_type_text(
            &name.text,
            bound,
            &name.span,
            self.context.declaration_scope,
        )?;
        Ok(())
    }

    fn resolve_value_reference(
        &self,
        name: &mut Name,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        if let Some((owner, variant)) = name.text.rsplit_once("::") {
            let owner =
                self.resolve_type_text(owner, bound, &name.span, self.context.declaration_scope)?;
            name.text = format!("{owner}::{variant}");
        } else {
            self.resolve_type_arguments(name, bound)?;
        }
        Ok(())
    }

    fn resolve_type_arguments(
        &self,
        name: &mut Name,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        name.text = self.resolve_type_argument_text(
            &name.text,
            bound,
            &name.span,
            self.context.declaration_scope,
        )?;
        Ok(())
    }

    fn resolve_type_argument_text(
        &self,
        text: &str,
        bound: &BTreeSet<String>,
        span: &Span,
        scope: scopes::ScopeId,
    ) -> Result<String, String> {
        let Some((base, args)) = tuples::type_parts(text) else {
            return Ok(text.into());
        };
        let args = args
            .iter()
            .map(|arg| self.resolve_type_text(arg, bound, span, scope))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("{base}<{}>", args.join(",")))
    }

    fn resolve_pattern_types(
        &self,
        pattern: &mut Pattern,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        match &mut pattern.kind {
            PatternKind::Named(name, children) => {
                self.resolve_value_reference(name, bound)?;
                if let Some(children) = children {
                    for child in children {
                        self.resolve_pattern_types(child, bound)?;
                    }
                }
            }
            PatternKind::Record(name, fields, _) => {
                self.resolve_type_reference(name, bound)?;
                for (_, pattern) in fields {
                    self.resolve_pattern_types(pattern, bound)?;
                }
            }
            PatternKind::Tuple(items) | PatternKind::Or(items) => {
                for item in items {
                    self.resolve_pattern_types(item, bound)?;
                }
            }
            PatternKind::Literal(..) => {}
        }
        Ok(())
    }

    fn resolve_condition_types(
        &self,
        condition: &mut Condition,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        match condition {
            Condition::Expr(value) => self.resolve_expression_types(value, bound),
            Condition::Let(pattern, value, guard) => {
                self.resolve_expression_types(value, bound)?;
                self.resolve_pattern_types(pattern, bound)?;
                if let Some(guard) = guard {
                    self.resolve_expression_types(guard, bound)?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn scoped_expression(&self, expression: &Expr) -> Result<Expr, String> {
        let mut expression = expression.clone();
        self.resolve_expression_types(&mut expression, &BTreeSet::new())?;
        Ok(expression)
    }

    fn resolve_expression_types(
        &self,
        expression: &mut Expr,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        match &mut expression.kind {
            // Each block registers its own type names before resolving its contents.
            ExprKind::Block(..) | ExprKind::Literal(..) => {}
            ExprKind::Var(name) => self.resolve_value_reference(name, bound)?,
            ExprKind::Call(name, args) => {
                self.resolve_value_reference(name, bound)?;
                for arg in args {
                    self.resolve_expression_types(&mut arg.value, bound)?;
                }
            }
            ExprKind::Array(items) | ExprKind::Tuple(items) => {
                for item in items {
                    self.resolve_expression_types(item, bound)?;
                }
            }
            ExprKind::Record(name, fields) => {
                self.resolve_type_reference(name, bound)?;
                for (_, value) in fields {
                    self.resolve_expression_types(value, bound)?;
                }
            }
            ExprKind::Lambda(parameters, body) => {
                for (_, ty) in parameters {
                    if let Some(ty) = ty {
                        self.resolve_type_reference(ty, bound)?;
                    }
                }
                self.resolve_expression_types(body, bound)?;
            }
            ExprKind::Field(value, name) => {
                self.resolve_expression_types(value, bound)?;
                self.resolve_value_reference(name, bound)?;
            }
            ExprKind::Unary(_, value) | ExprKind::Unwrap(value) | ExprKind::ReverseRange(value) => {
                self.resolve_expression_types(value, bound)?;
            }
            ExprKind::Repeat(a, b)
            | ExprKind::Range(a, b)
            | ExprKind::SteppedRange(a, b)
            | ExprKind::Logical(_, a, b)
            | ExprKind::Coalesce(a, b)
            | ExprKind::Index(a, b)
            | ExprKind::Binary(_, a, b)
            | ExprKind::Assign(_, a, b) => {
                self.resolve_expression_types(a, bound)?;
                self.resolve_expression_types(b, bound)?;
            }
            ExprKind::Invoke(value, args) => {
                self.resolve_expression_types(value, bound)?;
                for arg in args {
                    self.resolve_expression_types(&mut arg.value, bound)?;
                }
            }
            ExprKind::CompareChain(value, rest) => {
                self.resolve_expression_types(value, bound)?;
                for (_, value, _) in rest {
                    self.resolve_expression_types(value, bound)?;
                }
            }
            ExprKind::If(condition, yes, no) => {
                self.resolve_condition_types(condition, bound)?;
                self.resolve_expression_types(yes, bound)?;
                self.resolve_expression_types(no, bound)?;
            }
            ExprKind::Match(value, arms) => {
                self.resolve_expression_types(value, bound)?;
                for arm in arms {
                    self.resolve_pattern_types(&mut arm.pattern, bound)?;
                    if let Some(guard) = &mut arm.guard {
                        self.resolve_expression_types(guard, bound)?;
                    }
                    self.resolve_expression_types(&mut arm.body, bound)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn resolve_statement_type_names(
        &self,
        statements: &mut [Stmt],
    ) -> Result<(), String> {
        for statement in statements {
            self.resolve_statement_types(statement, &BTreeSet::new())?;
        }
        Ok(())
    }

    fn resolve_statement_types(
        &self,
        statement: &mut Stmt,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        match statement {
            Stmt::TypeAlias(name, target) => {
                target.text =
                    self.local_types.aliases[&self.context.declaration_scope][&name.text].clone();
            }
            Stmt::Struct(name, parameters, fields) => {
                if let Some(identity) = self
                    .local_types
                    .bindings
                    .get(&(self.context.declaration_scope, name.text.clone()))
                {
                    name.text = identity.clone();
                }
                let bound = bound
                    .iter()
                    .cloned()
                    .chain(parameters.iter().map(|p| p.text.clone()))
                    .collect();
                for (_, ty) in fields {
                    self.resolve_type_reference(ty, &bound)?;
                }
            }
            Stmt::Enum(name, parameters, variants) => {
                if let Some(identity) = self
                    .local_types
                    .bindings
                    .get(&(self.context.declaration_scope, name.text.clone()))
                {
                    name.text = identity.clone();
                }
                let bound = bound
                    .iter()
                    .cloned()
                    .chain(parameters.iter().map(|p| p.text.clone()))
                    .collect();
                for (_, fields) in variants {
                    for ty in fields {
                        self.resolve_type_reference(ty, &bound)?;
                    }
                }
            }
            Stmt::Type(name, _) => self.resolve_type_arguments(name, bound)?,
            Stmt::GenericExternType(name, parameters, _) => {
                let bound = parameters.iter().map(|p| p.text.clone()).collect();
                self.resolve_type_arguments(name, &bound)?;
            }
            Stmt::UserFunction(_, parameters, arguments, result, _)
            | Stmt::GenericExternFunction(_, parameters, arguments, result, _) => {
                let bound = bound
                    .iter()
                    .cloned()
                    .chain(parameters.iter().map(|p| p.text.clone()))
                    .collect();
                self.resolve_signature_types(arguments, result, &bound)?;
            }
            Stmt::Function(_, arguments, result, _) => {
                self.resolve_signature_types(arguments, result, bound)?;
            }
            Stmt::Let(_, ty, initializer) => {
                if let Some(ty) = ty {
                    self.resolve_type_reference(ty, bound)?;
                }
                if let Some(Initializer::Shared(value) | Initializer::Copied(value)) = initializer {
                    self.resolve_expression_types(value, bound)?;
                }
            }
            Stmt::LetElse(binding) => {
                if let Some(ty) = &mut binding.ty {
                    self.resolve_type_reference(ty, bound)?;
                }
                self.resolve_pattern_types(&mut binding.pattern, bound)?;
                let (Initializer::Shared(value) | Initializer::Copied(value)) =
                    &mut binding.initializer;
                self.resolve_expression_types(value, bound)?;
            }
            Stmt::Input(items) => {
                for item in items {
                    if let Some(ty) = &mut item.declared_type {
                        self.resolve_type_reference(ty, bound)?;
                    }
                    for arg in &mut item.args {
                        self.resolve_expression_types(&mut arg.value, bound)?;
                    }
                }
            }
            Stmt::Output(_, _, values) => {
                for value in values {
                    self.resolve_expression_types(value, bound)?;
                }
            }
            Stmt::Expr(value) | Stmt::Match(value) | Stmt::Return(_, Some(value)) => {
                self.resolve_expression_types(value, bound)?;
            }
            Stmt::If(condition, yes, no) | Stmt::While(condition, yes, no) => {
                self.resolve_condition_types(condition, bound)?;
                self.resolve_statement_types(yes, bound)?;
                if let Some(no) = no {
                    self.resolve_statement_types(no, bound)?;
                }
            }
            Stmt::For(binding, value, body, otherwise) => {
                self.resolve_expression_types(value, bound)?;
                if let ForBinding::Pattern(pattern, guard) = binding {
                    self.resolve_pattern_types(pattern, bound)?;
                    if let Some(guard) = guard {
                        self.resolve_expression_types(guard, bound)?;
                    }
                }
                self.resolve_statement_types(body, bound)?;
                if let Some(otherwise) = otherwise {
                    self.resolve_statement_types(otherwise, bound)?;
                }
            }
            Stmt::Labeled(_, body) | Stmt::Loop(body) => {
                self.resolve_statement_types(body, bound)?
            }
            Stmt::DoWhile(body, condition, otherwise) => {
                self.resolve_statement_types(body, bound)?;
                self.resolve_expression_types(condition, bound)?;
                if let Some(otherwise) = otherwise {
                    self.resolve_statement_types(otherwise, bound)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn resolve_signature_types(
        &self,
        arguments: &mut [(DeclaredName, Name)],
        result: &mut Option<Name>,
        bound: &BTreeSet<String>,
    ) -> Result<(), String> {
        for (parameter, ty) in arguments {
            self.resolve_type_reference(ty, bound)?;
            if let Some(ParameterDefault::Expression(default)) = parameter
                .keyword
                .as_mut()
                .and_then(|keyword| keyword.default.as_mut())
            {
                self.resolve_expression_types(default, bound)?;
            }
        }
        if let Some(result) = result {
            self.resolve_type_reference(result, bound)?;
        }
        Ok(())
    }

    pub(super) fn source_function_name<'a>(&self, name: &'a str) -> std::borrow::Cow<'a, str> {
        let base = tuples::type_parts(name).map_or(name, |(base, _)| base);
        if let Some(original) = self.local_types.names.get(base) {
            std::borrow::Cow::Owned(format!("{}{}", original.text, &name[base.len()..]))
        } else {
            std::borrow::Cow::Borrowed(name)
        }
    }
}

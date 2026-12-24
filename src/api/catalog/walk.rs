//! Traverse the parsed file before overload resolution and specialization.
use super::*;
use ast::{Expression as E, Statement as S, TypeDefinition};
pub(super) struct Declarations<'a> {
    origin: Origin,
    file: &'a str,
    add: &'a mut dyn FnMut(Entry),
    scope: Vec<String>,
    counts: BTreeMap<String, usize>,
}

impl<'a> Declarations<'a> {
    pub(super) fn new(origin: Origin, file: &'a str, add: &'a mut dyn FnMut(Entry)) -> Self {
        Self {
            origin,
            file,
            add,
            scope: vec![],
            counts: BTreeMap::new(),
        }
    }

    pub(super) fn items(&mut self, items: &[ast::Item]) {
        for item in items {
            match item {
                ast::Item::Function(f) => self.function(f),
                ast::Item::Statement(s) => self.statement(s),
                ast::Item::Include(_) => {}
                ast::Item::Contract(decl) => {
                    let owner = match &decl.head {
                        ast::ContractHead::Trait { name, .. } => name.text.clone(),
                        ast::ContractHead::Impl { target, .. } => type_text(target),
                    };
                    let mut header = contracts::header(self.origin, self.file, decl);
                    if let ast::ContractHead::Impl {
                        implemented: Some(t),
                        ..
                    } = &decl.head
                    {
                        header.implemented = Some(t.name.text.clone());
                    }
                    let implemented = header.implemented.clone();
                    let implementation = (header.kind == "impl").then(|| header.signature.clone());
                    self.emit(header);
                    for item in &decl.items {
                        let mut entry = contracts::member(self.origin, self.file, &owner, item);
                        if let Some(parent) = &implementation {
                            entry.implemented = implemented.clone();
                            entry.signature = format!("{parent} {{ {} }}", entry.signature);
                        }
                        let signature = format!("{} / {}", entry.qualified_name(), entry.signature);
                        self.emit(entry);
                        if let ast::AssociatedItem::Function { declaration: f, .. } = item {
                            self.within(&signature, false, |this| this.statements(&f.body));
                        }
                    }
                }
            }
        }
    }

    fn emit(&mut self, mut e: Entry) {
        e.scope = self.scope.clone();
        (self.add)(e);
    }

    fn within(&mut self, base: &str, numbered: bool, visit: impl FnOnce(&mut Self)) {
        let n = self.counts.entry(base.into()).or_default();
        *n += 1;
        let label = if numbered {
            format!("{base} {n}")
        } else if *n > 1 {
            format!("{base} [{n}]")
        } else {
            base.into()
        };
        self.scope.push(label);
        let outer = std::mem::take(&mut self.counts);
        visit(self);
        self.counts = outer;
        self.scope.pop();
    }

    fn function(&mut self, f: &ast::Function) {
        let e = function(self.origin, self.file, f);
        let signature = e.signature.clone();
        self.emit(e);
        self.within(&signature, false, |this| {
            for arg in &f.parameters {
                if let Some(default) = &arg.default {
                    this.expression(default);
                }
            }
            this.statements(&f.body);
        });
    }

    fn declaration(&mut self, d: &ast::TypeDeclaration) {
        let name = &d.name;
        let (kind, params) = match &d.definition {
            TypeDefinition::Alias(ty) => {
                self.emit(entry(
                    self.origin,
                    self.file,
                    name,
                    "type alias",
                    format!("type {} = {}", name.text, type_text(ty)),
                    None,
                ));
                return;
            }
            TypeDefinition::Record { parameters, .. } => ("struct", parameters),
            TypeDefinition::Enum { parameters, .. } => ("enum", parameters),
        };
        let params = generics(params);
        let mut e = entry(
            self.origin,
            self.file,
            name,
            kind,
            format!("{kind} {}{}", name.text, generic_suffix(&params)),
            None,
        );
        if !d.derives.is_empty() {
            let traits = d
                .derives
                .iter()
                .map(|n| n.text.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            e.signature = format!("#[derive({traits})] {}", e.signature);
        }
        e.type_parameters = params;
        self.emit(e);
        match &d.definition {
            TypeDefinition::Record { fields, .. } => {
                for (field, ty) in fields {
                    self.emit(entry(
                        self.origin,
                        self.file,
                        field,
                        "field",
                        format!("{}: {}", field.text, type_text(ty)),
                        Some(name.text.clone()),
                    ));
                }
            }
            TypeDefinition::Enum { variants, .. } => {
                for (variant, payload) in variants {
                    let mut sig = variant.text.clone();
                    if !payload.is_empty() {
                        sig.push_str(&format!(
                            "({})",
                            payload.iter().map(type_text).collect::<Vec<_>>().join(", ")
                        ));
                    }
                    self.emit(entry(
                        self.origin,
                        self.file,
                        variant,
                        "variant",
                        sig,
                        Some(name.text.clone()),
                    ));
                }
            }
            TypeDefinition::Alias(_) => unreachable!(),
        }
    }

    fn statements(&mut self, body: &[S]) {
        for s in body {
            self.statement(s);
        }
    }

    fn block(&mut self, body: &[S]) {
        self.within("block", true, |this| this.statements(body));
    }

    fn statement(&mut self, s: &S) {
        match s {
            S::Function(f) => self.function(f),
            S::TypeDeclaration(d) => self.declaration(d),
            S::Block(body) => self.block(body),
            S::Assign(a) => self.assignment(a),
            S::Call(c) => self.call(c),
            S::Read(inputs) => {
                for input in inputs {
                    self.expressions(&input.lengths);
                }
            }
            S::Discard(x) | S::Return { value: Some(x), .. } => self.expression(x),
            S::Write(xs, _) => self.expressions(xs),
            S::Let { value, failure, .. } => {
                self.expression(value);
                if let Some((_, body)) = failure {
                    self.block(body);
                }
            }
            S::Match(m) => self.match_arms(m, |this, body| this.block(body)),
            S::While {
                test_after_body,
                condition,
                body,
                else_block,
                ..
            } => {
                if *test_after_body {
                    self.block(body);
                    self.condition(condition);
                } else {
                    self.condition(condition);
                    self.block(body);
                }
                if !else_block.is_empty() {
                    self.block(else_block);
                }
            }
            S::For {
                binding,
                source,
                body,
                else_block,
                ..
            } => {
                match source.as_ref() {
                    ast::ForSource::Sequence(x) => self.expression(x),
                    ast::ForSource::Range {
                        start, end, step, ..
                    } => {
                        self.expression(start);
                        self.expression(end);
                        if let Some(step) = step {
                            self.expression(step);
                        }
                    }
                }
                if let ast::ForBinding::Pattern(p) = binding {
                    self.guard(p);
                }
                self.block(body);
                if !else_block.is_empty() {
                    self.block(else_block);
                }
            }
            S::If {
                condition,
                then_block,
                else_block,
            } => {
                self.condition(condition);
                self.block(then_block);
                if !else_block.is_empty() {
                    self.block(else_block);
                }
            }
            S::Uninitialized { .. }
            | S::Break(..)
            | S::Continue(..)
            | S::Return { value: None, .. } => {}
        }
    }

    fn condition(&mut self, c: &ast::Condition) {
        match c {
            ast::Condition::Expression(x) => self.expression(x),
            ast::Condition::Pattern { pattern, value } => {
                self.expression(value);
                self.guard(pattern);
            }
        }
    }

    fn guard(&mut self, p: &ast::GuardedPattern) {
        if let Some(g) = &p.guard {
            self.expression(g);
        }
    }

    fn match_arms<T>(&mut self, m: &ast::Match<T>, visit: impl Fn(&mut Self, &T)) {
        self.expression(&m.subject);
        self.within("match", true, |this| {
            for (p, body) in &m.arms {
                this.within("arm", true, |this| {
                    this.guard(p);
                    visit(this, body);
                });
            }
        });
    }

    fn assignment(&mut self, a: &ast::Assignment) {
        for index in &a.indices {
            if let ast::Projection::Index(_, x) = index {
                self.expression(x);
            }
        }
        self.expression(&a.value);
    }

    fn call(&mut self, c: &ast::Call) {
        if let Some(x) = &c.callee {
            self.expression(x);
        }
        self.expressions(&c.arguments);
    }

    fn expressions(&mut self, xs: &[E]) {
        for x in xs {
            self.expression(x);
        }
    }

    fn expression(&mut self, e: &E) {
        match e {
            E::Assignment { target, .. } => self.assignment(target),
            E::Block {
                statements, tail, ..
            } => self.within("block", true, |this| {
                this.statements(statements);
                this.expression(tail);
            }),
            E::Lambda { body, .. } => self.within("lambda", true, |this| {
                if let E::Block {
                    statements, tail, ..
                } = body.as_ref()
                {
                    this.statements(statements);
                    this.expression(tail);
                } else {
                    this.expression(body);
                }
            }),
            E::Match(m) => self.match_arms(m, Self::expression),
            E::Tuple { elements, .. }
            | E::Vector { elements, .. }
            | E::Variant {
                payload: elements, ..
            } => self.expressions(elements),
            E::Record { fields, .. } => {
                for (_, x) in fields {
                    self.expression(x);
                }
            }
            E::Field {
                receiver: operand, ..
            }
            | E::LogicalNot { operand, .. }
            | E::Negate { operand, .. }
            | E::Positive { operand, .. }
            | E::BitNot { operand, .. } => self.expression(operand),
            E::RepeatVector {
                value: left,
                length: right,
                ..
            }
            | E::Index {
                vector: left,
                index: right,
                ..
            }
            | E::Coalesce {
                option: left,
                fallback: right,
                ..
            }
            | E::Binary { left, right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            E::Call(c) | E::ThreeWay(c) => self.call(c),
            E::If {
                condition,
                then_value,
                else_value,
                ..
            } => {
                self.condition(condition);
                self.expression(then_value);
                self.expression(else_value);
            }
            E::Compare { left, first, rest } => {
                self.expression(left);
                self.expression(&first.right);
                for part in rest {
                    self.expression(&part.right);
                }
            }
            E::Unit(_)
            | E::Number(_)
            | E::Char(_)
            | E::Str(_)
            | E::Bool { .. }
            | E::Name(_)
            | E::SpecializedFunction(..) => {}
        }
    }
}

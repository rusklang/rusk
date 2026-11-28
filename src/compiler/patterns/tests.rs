use super::*;

#[test]
fn finite_product_coverage_agrees_with_an_independent_enumeration() {
    // Index the nine pairs in row order using A(false), A(true), B on each axis.
    let all_pairs = (1u16 << 9) - 1;
    let masks = [
        ("(A(false),_)", 1 | (1 << 1) | (1 << 2)),
        ("(_,A(true))", (1 << 1) | (1 << 4) | (1 << 7)),
        ("(A(_),B)", (1 << 2) | (1 << 5)),
        ("(B,A(_))", (1 << 6) | (1 << 7)),
        ("(A(true),A(false))", 1 << 3),
        ("(B,B)", 1 << 8),
        ("(A(true)|B,_)", all_pairs & !((1 << 3) - 1)),
        ("_", all_pairs),
    ];
    let arms = masks
        .iter()
        .map(|(pattern, _)| format!("{pattern}=>0,"))
        .collect::<String>();
    let source = format!("match value{{{arms}}}");
    let statements = crate::frontend::parse(&source, "finite-product.rusk").unwrap();
    let [
        Stmt::Match(Expr {
            kind: ExprKind::Match(_, arms),
            span,
        }),
    ] = statements.as_slice()
    else {
        panic!("expected one match statement");
    };
    assert_eq!(arms.len(), masks.len());

    let primitive_types = crate::frontend::parse(
        include_str!("../../../lib/core/types.rusk"),
        "core/types.rusk",
    )
    .unwrap();
    let declarations = crate::frontend::parse("enum E{A(Bool),B}", &span.file).unwrap();
    let mut compiler = Compiler::default();
    compiler
        .register_declarations(&mut [
            Source::standard(primitive_types),
            Source::user(declarations),
        ])
        .unwrap();
    let pair = Name {
        constant: None,
        text: "Tuple<E,E>".into(),
        span: span.clone(),
    };
    compiler.check_type(&pair).unwrap();

    for subset in 0..(1 << masks.len()) {
        let mut covered = 0;
        let mut unreachable = false;
        let mut selected = vec![];
        for (index, (arm, (_, mask))) in arms.iter().zip(&masks).enumerate() {
            if subset & (1 << index) != 0 {
                unreachable |= mask & !covered == 0;
                covered |= mask;
                selected.push(arm.clone());
            }
        }
        let expected = if unreachable {
            Some("unreachable match arm")
        } else if covered != all_pairs {
            Some("non-exhaustive match")
        } else {
            None
        };
        let result = compiler
            .clone()
            .check_match_patterns(&selected, &pair.text, span)
            .map(|_| ());
        assert_eq!(
            result.is_ok(),
            expected.is_none(),
            "subset={subset}: {result:?}"
        );
        if let Err(error) = result {
            assert!(
                error.contains(expected.unwrap()),
                "subset={subset}: {error}"
            );
        }
    }
}

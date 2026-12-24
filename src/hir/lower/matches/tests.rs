use super::{Coverage, Pattern, Type, Value};
use crate::{
    hir::types::RecordType,
    source::{Position, SourceFiles},
    types::RecordAccess,
};

#[test]
fn finite_product_coverage_matches_enumeration() {
    let e = Type::Record {
        definition: RecordType {
            is_closure: false,
            access: RecordAccess::Public,
            id: 0,
            name: "E".into(),
            position: Position {
                file: SourceFiles::default().add("product.rusk".into(), None),
                line: 1,
                column: 1,
            },
            parameter_kinds: vec![],
            variants: vec![("A".into(), 1), ("B".into(), 0)],
        }
        .into(),
        arguments: [].into(),
    };
    let ty = Type::Tuple([e.clone(), e.clone()].into());
    let pair = |x, y| Pattern::Fields(vec![(e.clone(), x), (e.clone(), y)]);
    let a = |inner| Pattern::Variant {
        index: 0,
        element: Type::Bool,
        inner: Box::new(inner),
    };
    let lit = |v| a(Pattern::Literal(Box::new(Value::Bool(v))));
    let b = || Pattern::Variant {
        index: 1,
        element: Type::Unit,
        inner: Box::new(Pattern::Wildcard),
    };

    // Rows and columns in the truth table are A(false), A(true), B.
    use Pattern::Wildcard as Any;
    let arms = [
        (pair(lit(false), Any), 0b111_000_000),
        (pair(Any, lit(true)), 0b010_010_010),
        (pair(a(Any), b()), 0b001_001_000),
        (pair(b(), a(Any)), 0b000_000_110),
        (pair(lit(true), lit(false)), 0b000_100_000),
        (pair(b(), b()), 0b000_000_001),
        (pair(Pattern::Or(vec![lit(true), b()]), Any), 0b000_111_111),
        (Any, 0b111_111_111),
    ];
    for subset in 0..1 << arms.len() {
        let mut coverage = Coverage::default();
        let mut covered = 0;
        for (i, (pattern, mask)) in arms.iter().enumerate() {
            if subset & (1 << i) == 0 {
                continue;
            }
            let useful = mask & !covered != 0;
            assert_eq!(
                coverage.admit(pattern, &ty, true).unwrap(),
                useful,
                "guarded {subset}/{i}"
            );
            assert_eq!(
                coverage.admit(pattern, &ty, false).unwrap(),
                useful,
                "arm {subset}/{i}"
            );
            covered |= mask;
        }
        assert_eq!(
            coverage.missing(&ty).unwrap().is_none(),
            covered == 0x1ff,
            "subset {subset}"
        );
    }
}

#[test]
fn product_limits_do_not_turn_unknown_coverage_into_a_match() {
    use super::product::{Cell, Head, useful};
    for width in [256, 257] {
        let mut row = vec![Cell::Any; width];
        row[width - 1] = Cell::Constructor(Head::Literal(super::Literal::Bool(true)), vec![]);
        let result = useful(&[row], &vec![Cell::Any; width], &vec![Type::Bool; width]);
        if width == 256 {
            assert_eq!(result, Ok(true));
        } else {
            assert_eq!(result, Err("pattern analysis limit exceeded"));
        }
    }
}

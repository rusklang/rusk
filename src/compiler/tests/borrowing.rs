use super::*;

#[test]
fn borrows_read_only_value_parameters_and_snapshots_before_later_writes() {
    let source = "fn first(xs:Vec<Int>, n:Int)->Int{return xs[0];} fn bump(ref xs:Vec<Int>)->Int{xs[0]+=1;return 0;} let xs=[1]; wt first(xs,3),first(xs,bump(xs));";
    let unit = load(source, Path::new("borrow.rusk")).unwrap();
    let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
    let program = lir::lower(&hir, &unit.0.sources).unwrap();
    let slots: Vec<_> = program
        .entry
        .blocks
        .iter()
        .flat_map(|b| &b.operations)
        .filter_map(|op| match op {
            lir::Operation::Call {
                function: lir::FunctionId(0),
                arguments,
                ..
            } => match arguments[0] {
                lir::CallArgument::Ref(id) => Some(id.0),
                _ => panic!("expected a borrowed slot"),
            },
            _ => None,
        })
        .collect();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0], 0);
    assert_ne!(slots[1], 0);
}
#[test]
fn field_borrows_preserve_copy_arguments_and_require_named_user_refs() {
    let prefix = "struct Box { xs: Vec<Int>; } fn first(xs: Vec<Int>, n: Int) -> Int {return xs[0];} fn replace(ref box: Box) -> Int {box = Box {xs: [9]}; return 0;} let b = Box {xs: [1]};";
    let source = format!("{prefix} wt first(b.xs, 0), first(b.xs, replace(b));");
    let unit = load(&source, Path::new("field.rusk")).unwrap();
    let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
    let program = lir::lower(&hir, &unit.0.sources).unwrap();
    let calls = program
        .entry
        .blocks
        .iter()
        .flat_map(|b| &b.operations)
        .filter_map(|op| match op {
            lir::Operation::Call {
                function: lir::FunctionId(0),
                arguments,
                ..
            } => Some(&arguments[0]),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(matches!(
        &calls[..],
        [
            lir::CallArgument::FieldRef { .. },
            lir::CallArgument::Ref(_)
        ]
    ));
    let source =
        format!("{prefix} fn clear_items(ref xs: Vec<Int>) {{ xs = []; }} clear_items(b.xs);");
    let unit = load(&source, Path::new("field.rusk")).unwrap();
    assert!(
        hir::lower(&unit.0.ast, &unit.0.sources)
            .err()
            .unwrap()
            .contains("must be a variable")
    );
}

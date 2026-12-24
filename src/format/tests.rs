use super::*;

#[test]
fn syntax_layout_keeps_generics_unary_operators_and_array_repetition_distinct() {
    let input = "fn f<T>(x:Vec<(Int,T)>)->Int{let a=- -1;let b=[a;3];return b[0]+x[0][0];}wt 1<2,3>2;wt 3>(2);f::<Int>([]);";
    let formatted = source(input, "test.rusk").unwrap();
    assert!(
        formatted.contains("fn f<T>(x: Vec<(Int, T)>) -> Int {"),
        "{formatted}"
    );
    assert!(formatted.contains("let a = - -1;"), "{formatted}");
    assert!(formatted.contains("[a; 3]"), "{formatted}");
    assert!(formatted.contains("b[0] + x[0][0]"), "{formatted}");
    assert!(formatted.contains("wt 1 < 2, 3 > 2;"), "{formatted}");
    assert!(formatted.contains("wt 3 > (2);"), "{formatted}");
    assert!(formatted.contains("f::<Int>([]);"), "{formatted}");
    assert_eq!(source(&formatted, "test.rusk").unwrap(), formatted);
    ast_without_spans(&formatted, "test.rusk");
}

#[test]
fn output_keywords_keep_tuple_arguments_and_empty_statements() {
    let formatted = source("wr(1,2);wf(3,4);wr;wf;", "test.rusk").unwrap();
    assert_eq!(formatted, "wr (1, 2);\nwf (3, 4);\nwr;\nwf;\n");
}

#[test]
fn compound_shifts_stay_joined_and_type_arguments_keep_their_closing_tokens() {
    let input = "let x=1;x<<=2;x>>=1;x&=3;x|=4;x^=1;x**=2;wt f::<Int>>=f::<Int>;";
    let formatted = source(input, "test.rusk").unwrap();
    assert_eq!(
        formatted,
        "let x = 1;\nx <<= 2;\nx >>= 1;\nx &= 3;\nx |= 4;\nx ^= 1;\nx **= 2;\nwt f::<Int> >= f::<Int>;\n"
    );
    assert_eq!(
        ast_without_spans(input, "test.rusk"),
        ast_without_spans(&formatted, "test.rusk")
    );
}

#[test]
fn literals_comments_semicolons_and_loop_labels_survive() {
    let input = "//! file\n/// function\nfn f(){outer // label\n :loop{let x={1};wt \"// \\\"\", '\\n';// tail\nbreak outer;}}\n";
    let formatted = source(input, "test.rusk").unwrap();
    assert_eq!(source(&formatted, "test.rusk").unwrap(), formatted);
    ast_without_spans(&formatted, "test.rusk");
    assert!(formatted.contains("\"// \\\"\""));
    assert!(formatted.contains("/// function\nfn f()"));
    assert!(formatted.contains("1\n        };"), "{formatted}");
}

#[test]
fn do_while_keeps_its_condition_with_the_body() {
    let input = "outer:do{continue outer;}while(false);do{wt 1;}while false else{wt 2;}while true{break;}while false{}";
    let formatted = source(input, "test.rusk").unwrap();
    assert_eq!(
        formatted,
        "outer: do {\n    continue outer;\n} while (false);\ndo {\n    wt 1;\n} while false else {\n    wt 2;\n}\nwhile true {\n    break;\n}\nwhile false {}\n"
    );
    assert_eq!(source(&formatted, "test.rusk").unwrap(), formatted);
}

fn ast_without_spans(text: &str, path: &str) -> String {
    let mut files = crate::source::SourceFiles::default();
    let file = files.add(path.into(), Some(text.to_owned()));
    let tree = crate::syntax::parse_file(text, file, &files).unwrap();
    let ast = format!("{tree:#?}");
    let mut skipping = false;
    let mut temporaries = std::collections::BTreeMap::new();
    ast.lines()
        .filter(|line| {
            if line.trim_end().ends_with("Position {") {
                skipping = true;
                return false;
            }
            if skipping {
                if line.trim().starts_with('}') {
                    skipping = false;
                }
                return false;
            }
            true
        })
        .map(|line| {
            // Tuple assignments synthesize names from line and column.
            // Preserve which references resolve to the same temporary.
            if line.trim_start().starts_with("text: \"$assigned") {
                let next = temporaries.len();
                let id = temporaries.entry(line.trim()).or_insert(next);
                format!("temporary {id}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_library_and_example_source_keeps_its_ast_and_formats_idempotently() {
    fn sources(path: &std::path::Path, result: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == "v0.1") {
                continue;
            }
            if path.is_dir() {
                sources(&path, result);
            } else if path.extension().is_some_and(|ext| ext == "rusk") {
                result.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths = vec![];
    sources(&root.join("lib"), &mut paths);
    for directory in ["examples", "verification", "tests/cases"] {
        sources(&root.join(directory), &mut paths);
    }
    assert!(
        paths.len() >= 758,
        "the whole source corpus must be checked"
    );
    for path in paths {
        let name = path.to_string_lossy();
        let text = std::fs::read_to_string(&path).unwrap();
        let formatted = source(&text, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            source(&formatted, &name).unwrap(),
            formatted,
            "idempotence: {name}"
        );
        assert_eq!(
            ast_without_spans(&text, &name),
            ast_without_spans(&formatted, &name),
            "AST: {name}"
        );
    }
}

#[test]
fn expressions_patterns_and_comments_keep_their_syntax() {
    for input in [
        "enum E<T>{A(T),B}fn f<T>(x:T)->E<T>{return E::A(x);}match f(1){E::A(-1)=>{},E::A(x) if x>0=>{wt x;},E::B=>{}}",
        "let x=if true{{1}}else{2};let f=(x:Int)=>{let y={x};y};wt f(x),[f(1);3];",
        "fn f(a:Int,*,start:Int=a+1,enabled:Bool=true)->Int{return start;}wt f(2,enabled:false,start:3);",
        "let a=[1,2];wt a.map((x:Int)=>x+1).fold(0,(total:Int,x:Int)=>total+x);match true{ok if (ok)=>{wt ok;}}",
        "fn f(x:Vec<Int>){for (i,v) in [(0,1)]{if v>0{continue;}else{break;}}while let Some(x)=None{wt x;}}",
        "outer:for let Some((x,-1)) in [Some((2,-1)),None] if x>0{wt x;continue outer;}else{wt 0;}",
        "let n=2;outer:rep i,n{rep (n+1){break outer;}}else{wt 0;}rep n{wt n;}",
        "let n=2;outer:rrep i,{n+1}{wt i;if i==1{continue outer;}}else{wt 0;}",
        "outer:rrep i,first(1,2),{3}{rep j,i,i+2{wt i,j;}}else{wt 0;}",
        "rrep i,2,10,step(3,4){rep j,0,i,2{wt i,j;}}else{wt 0;}",
        "fn f(o:Option<Int>)->Int{let Some(x)=o else{return 0;};if x>1{return x;}else if let Some(y)=o if y==1{return y;}return -1;}",
        "let a=1;let b={a};(a,b)=(b,a);wt {a}+{b},({a},[b;2]);",
    ] {
        let formatted = source(input, "test.rusk").unwrap();
        assert_eq!(
            ast_without_spans(input, "test.rusk"),
            ast_without_spans(&formatted, "test.rusk")
        );
        assert_eq!(source(&formatted, "test.rusk").unwrap(), formatted);
    }
}

#[test]
fn inline_documentation_is_not_promoted_and_blank_lines_keep_comments_detached() {
    for input in [
        "struct S{ /// inline field\nx:Int;}",
        "fn f( /// inline parameter\nx:Int){}",
        "/// detached\n\nfn f(){}",
        "/// interrupted\n// ordinary\nfn f(){}",
        "//! file\r\nstruct S{\r\n/// attached\r\nx:Int;}",
        "enum E{A(Int)}match E::A(1){E::A(-1)=>{}}",
    ] {
        let formatted = source(input, "test.rusk").unwrap();
        assert_eq!(source(&formatted, "test.rusk").unwrap(), formatted);
        assert_eq!(
            ast_without_spans(input, "test.rusk"),
            ast_without_spans(&formatted, "test.rusk")
        );
    }
}

#[test]
fn long_argument_groups_break_and_formatting_is_idempotent() {
    let input = format!(
        "wt f({});",
        (0..25)
            .map(|i| format!("argument_{i}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let formatted = source(&input, "long.rusk").unwrap();
    assert!(formatted.contains("f(\n"), "{formatted}");
    assert!(formatted.contains("    argument_0,"), "{formatted}");
    assert_eq!(source(&formatted, "long.rusk").unwrap(), formatted);
}

#[test]
fn formatter_does_not_require_types_or_include_targets() {
    let formatted = source(
        "include \"missing.rusk\";let x:Unknown=missing();",
        "test.rusk",
    )
    .unwrap();
    assert!(formatted.contains("Unknown = missing()"));
}

#[test]
fn format_directives_and_ref_parameters() {
    let text = "#interactive\nfn bump(ref n:Int){n+=1;}let x=1;bump(x);wt x;";
    let expected =
        "#interactive\nfn bump(ref n: Int) {\n    n += 1;\n}\nlet x = 1;\nbump(x);\nwt x;\n";
    assert_eq!(source(text, "test.rusk").unwrap(), expected);
    assert_eq!(
        ast_without_spans(text, "test.rusk"),
        ast_without_spans(expected, "test.rusk")
    );
}

#[test]
fn empty_files_and_detached_comments() {
    assert_eq!(source(" \r\n", "empty").unwrap(), "");
    assert_eq!(source("// only\r\n", "comment").unwrap(), "// only\n");
    let text = "fn f(){\r\n\r\n/// before\r\nwt 1; // after\r\n\r\n}";
    assert_eq!(
        source(text, "test").unwrap(),
        "fn f() {\n\n    /// before\n    wt 1; // after\n\n}\n"
    );
}

#[test]
fn declarations_end_before_blocks_and_tuple_expressions() {
    let input = "struct A{}{wt 1;}enum E{X}{wt 2;}let pair={fn f()->Int{return 1;}(f(),2)};";
    let formatted = source(input, "local.rusk").unwrap();
    assert_eq!(formatted.matches("}\n{").count(), 2, "{formatted}");
    assert!(formatted.contains("}\n    (f(), 2)"), "{formatted}");
    assert_eq!(
        ast_without_spans(input, "local.rusk"),
        ast_without_spans(&formatted, "local.rusk")
    );
    assert_eq!(source(&formatted, "local.rusk").unwrap(), formatted);
}

#[test]
fn trait_layout_preserves_attributes_bounds_and_methods() {
    let input = "#[derive(Ord,Hash)]struct X{}trait A<T>:B+C{type Output;fn get(self)->Self::Output;fn clear(ref self){}fn size(self)->Int{return 1;}}impl<T:Ord>A<T> for X where T:Add<T,Output=T>{type Output=Int;fn get(self)->Int{return 0;}}";
    let formatted = source(input, "trait.rusk").unwrap();
    assert!(
        formatted.contains("#[derive(Ord, Hash)]\nstruct X"),
        "{formatted}"
    );
    assert!(formatted.contains("trait A<T>: B + C {"), "{formatted}");
    assert!(
        formatted.contains("clear(ref self) {}\n    fn size"),
        "{formatted}"
    );
    assert_eq!(source(&formatted, "trait.rusk").unwrap(), formatted);
    assert_eq!(
        ast_without_spans(input, "trait.rusk"),
        ast_without_spans(&formatted, "trait.rusk")
    );
}

#[test]
fn slice_endpoints_and_comments_round_trip() {
    let input = "wt a[..],a[1..],a[..-1],a[1..2],a[-2.. // end\n];";
    let formatted = source(input, "slices.rusk").unwrap();
    assert!(
        formatted.contains("a[..], a[1..], a[..-1], a[1..2]"),
        "{formatted}"
    );
    assert_eq!(source(&formatted, "slices.rusk").unwrap(), formatted);
    assert_eq!(
        ast_without_spans(input, "slices.rusk"),
        ast_without_spans(&formatted, "slices.rusk")
    );
}

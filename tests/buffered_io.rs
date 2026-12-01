mod support;
use support::Case;

#[test]
fn rd_initializes_and_rebinds_existing_names_in_input_order() {
    support::assert_output(
        r#"
        struct Point { x: Int; y: Int; }
        fn __read__() -> Point { in x, y: Int; return Point { x: x, y: y }; }
        let n := 1;
        let old := n;
        let values: Vec<Int>;
        fixed let point: Point;
        { rd n, values(n), point; }
        wt old, n, values, point.x, point.y;
        rd n, n;
        wt n;
        "#,
        "2 10 20 3 4 5 6",
        "1 2 10 20 3 4\n6\n",
    );
}

#[test]
fn rd_requires_an_existing_rebindable_or_uninitialized_name() {
    for (source, expected) in [
        ("rd missing;", "unknown variable 'missing'"),
        (
            "fixed let x: Int; rd x; rd x;",
            "cannot rebind fixed variable",
        ),
    ] {
        let output = Case::new(source).compile();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn input_tokens_and_output_cross_buffer_boundaries() {
    let case = Case::new("in a:Int,s:Str,b:Int; wt a,s,b;");
    let text = "x".repeat(131_100);
    let input = format!(
        "{}+9223372036854775807 {} -9223372036854775808",
        " ".repeat(65530),
        text
    );
    let out = case.run(&input);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("9223372036854775807 {text} -9223372036854775808\n")
    );
}

#[test]
fn integer_tokens_can_exceed_the_stack_buffer() {
    let case = Case::new("in a:Int,b:Int; wt a,b;");
    let input = format!(
        "{}+{}42 -{}7",
        " ".repeat(65529),
        "0".repeat(40),
        "0".repeat(40)
    );
    for options in [&[][..], &["--no-opt"][..]] {
        let out = case.run_with_options(&input, options);
        assert!(out.status.success());
        assert_eq!(out.stdout, b"42 -7\n");
        let invalid = case.execute(&format!("{}x", "0".repeat(40)));
        assert!(!invalid.status.success());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid integer input"));
    }
}

#[test]
fn token_character_and_line_input_share_one_buffer() {
    let case = Case::new(
        "in n:Int; let rest:=read_line(); in c:Char; let tail:=read_line(); let last:=read_line(); wt n,rest,c,tail,last;",
    );
    let out = case.run("12 remaining\r\n  X tail\nlast");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"12  remaining X  tail last\n");
    let out = Case::new(r#"let s:="a\u0000b"; wt s; let c:='\0'; wt c;"#).run("");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\0b\n\0\n");
}

#[test]
fn extern_iostreams_interoperate_with_buffered_helpers() {
    let out=Case::new(r#"
extern fn external_read()->Int {
 cpp_name:"external_read",
 code:"Obj<std::int64_t> external_read(Loc){std::int64_t n; std::cin>>n; std::cout<<\"external \"; return make_obj<std::int64_t>(n);}",
}
in first:Int; wt first; let second:=external_read(); in third:Int; wt second,third;
"#).run("1 2 3");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"1\nexternal 2 3\n");
}

#[test]
fn invalid_tokens_at_buffer_edges_are_located() {
    let case = Case::new("in x:Int; wt x;");
    let out = case.run("0");
    assert!(out.status.success());
    for token in [
        "9223372036854775808",
        "-9223372036854775809",
        "+",
        "--1",
        "12x",
        "",
    ] {
        let out = case.execute(&format!("{}{token}", " ".repeat(65530)));
        assert!(!out.status.success(), "{token}");
        assert!(out.stdout.is_empty());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("main.rusk:1:4:"), "{error}");
    }
}

#[test]
fn output_statements_share_formatting_and_control_line_endings() {
    let out = Case::new(
        r#"
        wr; wr (1, 2), [3, 4]; wr "!"; wf;
        wf "?", 5; wt; wt 6; wr 7, 8;
    "#,
    )
    .run("");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"1 2 3 4!\n? 5\n\n6\n7 8");
}

#[test]
fn flushed_query_is_readable_before_the_next_reply() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    let case = Case::new(r#"in n: Int; wf "?", n; in answer: Int; wt answer;"#);
    let out = case.run("2\n5\n");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"? 2\n5\n");

    let mut child = Command::new(case.0.join("main"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut query = String::new();
        output.read_line(&mut query).unwrap();
        let _ = sender.send(query);
        output
    });

    writeln!(input, "2").unwrap();
    let query = receiver.recv_timeout(Duration::from_secs(10));
    if query.is_err() {
        let _ = child.kill();
        child.wait().unwrap();
    }
    assert_eq!(
        query.expect("query should arrive while stdin is open"),
        "? 2\n"
    );
    writeln!(input, "5").unwrap();
    drop(input);
    let mut answer = String::new();
    reader.join().unwrap().read_line(&mut answer).unwrap();
    assert_eq!(answer, "5\n");
    assert!(child.wait().unwrap().success());
}

#[test]
fn structured_input_and_eof_read_preserve_token_order() {
    support::assert_output(
        r#"
in a(2,2):Vec<Vec<Int>>,p:(Int,(Str,Char)),rows(2):Vec<(Int,Str)>;
wt a,p,rows;
let total:=0;while true{let value:=try_read::<Int>();if value.is_none(){break;}total+=value?!;}
wt total,try_read::<Str>().is_none();
"#,
        "1 2 3 4 5 hi z 6 x 7 y 10 20 \n\t",
        "1 2 3 4 5 hi z 6 x 7 y\n30 Yes\n",
    );
    support::assert_output(
        "in empty(0,3):Vec<Vec<Int>>;wt empty.len();wt try_read::<Char>().is_none();",
        "",
        "0\nYes\n",
    );
}

#[test]
fn graph_input_supports_edge_formats_and_rebinding() {
    support::assert_output(
        r#"
in n, m: Int, g(n, m): Graph;
wt g.edge_count(), g.neighbors(1);
let old := g;
rd g(n, m, weighted: true, directed: true);
wt g.neighbors(2).len(), dijkstra(g, 0)[2].unwrap(), old.neighbors(2);
in directed(2, 1, 0, false, true): Graph, empty(0, 0): Graph;
in shifted(2, 1, -1): Graph, weighted(3, 1, 1, true): Graph, next: Int;
wt directed.neighbors(0), directed.neighbors(1).len(), empty.is_empty(), next;
wt shifted.neighbors(1), weighted.neighbors(2);
"#,
        "3 2 1 2 2 3 1 2 3 2 3 4 0 1 1 2 0 1 8 77",
        "2 0 1 2 1\n0 7 1 1\n1 1 0 Yes 77\n0 1 1 8\n",
    );
}

#[test]
fn input_names_can_select_defaults_in_any_order() {
    support::assert_output(
        r#"
struct Packet { fields: (Int, Int, Int, Int, Int); }
fn trace(value: Int) -> Int {
    wt value;
    return value;
}
fn __read__(count: Int, *, first: Int = trace(4), second: Int = trace(5), third: Int = trace(6)) -> Packet {
    in value: Int;
    return Packet { fields: (count, first, second, third, value) };
}
in packet(trace(1), third: trace(3), first: trace(2)): Packet;
wt packet.fields;
rd packet(trace(8), second: trace(7));
wt packet.fields;

in weighted(2, 1, weighted: true): Graph;
wt weighted.neighbors(1);
in directed(2, 1, directed: true, padding: 0): Graph;
wt directed.neighbors(0), directed.neighbors(1).len();
"#,
        "73 91 1 2 12 0 1",
        "1\n3\n2\n5\n1 2 5 3 73\n8\n7\n4\n6\n8 4 7 6 91\n0 12\n1 1 0\n",
    );
}

#[test]
fn input_names_use_normal_argument_diagnostics() {
    for (program, expected) in [
        (
            "in g(2, 1, weight: true): Graph;",
            "unknown named argument 'weight'",
        ),
        (
            "let g: Graph; rd g(2, 1, weighted: true, weighted: false);",
            "duplicate named argument 'weighted'",
        ),
        (
            "in g(2, weighted: true, 1): Graph;",
            "positional argument follows a named argument",
        ),
    ] {
        let output = Case::new(program).compile();
        assert!(!output.status.success(), "{program}");
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(message.contains(expected), "{program}: {message}");
    }
}

#[test]
fn graph_input_rejects_invalid_parameters_and_incomplete_edges() {
    let case = Case::new(
        r#"
in n, m, padding: Int;
in g(n, m, padding, true, false): Graph;
wt g.edge_count();
"#,
    );
    let failures = [
        ("2 -1 0", "assertion failed"),
        ("2 1 -1 0 2 9", "assertion failed"),
        ("2 1 1 9223372036854775807 1 9", "integer overflow"),
        ("2 1 0 0 2 9", "assertion failed"),
        ("2 1 0 0 1", "unexpected end of input"),
    ];
    for (i, (input, expected)) in failures.into_iter().enumerate() {
        let output = if i == 0 {
            case.run(input)
        } else {
            case.execute(input)
        };
        assert_eq!(output.status.code(), Some(1), "{input}");
        assert!(output.stdout.is_empty(), "{input}");
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            message.contains("main.rusk:3:4:") && message.contains(expected),
            "{input}: {message}"
        );
    }
}

#[test]
fn tree_input_reads_exactly_one_less_edge_than_vertices() {
    support::assert_output(
        r#"
in one(1): Tree, roads(3, weighted: true): Tree, next: Int;
wt one.len(), roads.neighbors(1), next;
let previous := roads;
rd roads(3, padding: 0);
wt RootedTree(roads, 0).postorder(), roads.neighbors(0), previous.neighbors(0);
"#,
        "1 2 -5 2 3 7 42 0 1 0 2",
        "1 0 -5 2 7 42\n1 2 0 1 1 2 1 1 -5\n",
    );
}

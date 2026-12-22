//! Record grammar alternatives selected by Parol. No hooks in production builds.
use super::rusk_parser::{rusk_grammar_scanner::RuskGrammarScanner, *};
use parol_runtime::{
    ParseTreeType, Token, TokenStream,
    parser::{LLKParser, ParseType, UserActionsTrait},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Hits(BTreeSet<usize>);

impl<'t> UserActionsTrait<'t> for Hits {
    fn call_semantic_action_for_production_number(
        &mut self,
        id: usize,
        _: &[ParseTreeType<'t>],
    ) -> parol_runtime::Result<()> {
        self.0.insert(id);
        Ok(())
    }
    fn on_comment(&mut self, _: Token<'t>) {}
}

fn sources(dir: &Path, files: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() && path.file_name().unwrap() != "v0.1" {
            sources(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rusk") {
            files.insert(path);
        }
    }
}

#[test]
#[ignore = "writes target/language-coverage.json"]
fn grammar_coverage() {
    let mut files = BTreeSet::new();
    for dir in [
        "tests/cases",
        "tests/compile_errors",
        "examples",
        "verification",
        "lib",
    ] {
        sources(Path::new(dir), &mut files);
    }
    let scanner = RuskGrammarScanner::new();
    let k = LOOKAHEAD_AUTOMATA.iter().map(|dfa| dfa.k).max().unwrap();
    let mut usage = vec![Vec::new(); PRODUCTIONS.len()];
    for path in &files {
        let source = fs::read_to_string(path).unwrap();
        let mut parser = LLKParser::new(
            PRODUCTIONS[0].lhs,
            LOOKAHEAD_AUTOMATA,
            PRODUCTIONS,
            TERMINAL_NAMES,
            NON_TERMINALS,
        );
        parser.trim_parse_tree();
        let tokens = TokenStream::new_with_skip_tokens(
            &source,
            path,
            scanner.scanner_impl.clone(),
            &RuskGrammarScanner::match_function,
            k,
            SKIP_TOKENS_BY_SCANNER_STATE,
        )
        .unwrap();
        let mut hits = Hits::default();
        parser
            .parse(tokens, &mut hits)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for id in hits.0 {
            usage[id].push(path);
        }
    }
    let mut used = BTreeSet::new();
    let mut rules = Vec::new();
    for (id, production) in PRODUCTIONS.iter().enumerate() {
        let name = NON_TERMINALS[production.lhs];
        let rhs: Vec<_> = production
            .production
            .iter()
            .rev()
            .map(|symbol| match *symbol {
                ParseType::N(n) => NON_TERMINALS[n],
                ParseType::T(t) => TERMINAL_NAMES[t as usize],
                ParseType::E(_) => unreachable!(),
            })
            .collect();
        if usage[id].is_empty() {
            println!("unseen {name} -> {}", rhs.join(" "));
        } else {
            used.insert(name);
        }
        rules.push(serde_json::json!({"name":name, "rhs":rhs, "files":usage[id]}));
    }
    println!(
        "{} files, {}/{} nonterminals, {}/{} productions",
        files.len(),
        used.len(),
        NON_TERMINALS.len(),
        usage.iter().filter(|v| !v.is_empty()).count(),
        PRODUCTIONS.len()
    );
    fs::create_dir_all("target").unwrap();
    fs::write(
        "target/language-coverage.json",
        serde_json::to_vec_pretty(&rules).unwrap(),
    )
    .unwrap();
    assert!(
        usage.iter().all(|files| !files.is_empty()),
        "add a source example for every unseen grammar production listed above"
    );
}

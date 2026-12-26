mod modules;
use modules::MODULES;
mod tuples;
use crate::{
    source::SourceFiles,
    syntax::{self, ast},
};
use std::collections::HashSet;

pub(super) struct Module {
    pub(super) path: &'static str,
    source: &'static str,
    private: &'static [&'static str],
    opaque: &'static [&'static str],
    immutable: &'static [&'static str],
    intrinsics: &'static [&'static str],
}

pub(crate) fn documented_modules() -> impl Iterator<
    Item = (
        &'static str,
        &'static str,
        &'static [&'static str],
        Vec<&'static str>,
    ),
> {
    MODULES.iter().map(|module| {
        // Both access modes restrict field reads to the declaring file.
        let hidden = module
            .opaque
            .iter()
            .chain(module.immutable)
            .copied()
            .collect();
        (module.path, module.source, module.private, hidden)
    })
}

// An explicit copy of a bundled module keeps its real path for diagnostics
// and dependencies, including when the project or the binary is relocated.
pub(super) fn bundled_module(source: &str) -> Option<&'static Module> {
    MODULES.iter().find(|module| module.source == source)
}

impl Module {
    pub(super) fn declare(
        &self,
        item: ast::Item,
        program: &mut ast::Program,
    ) -> Result<(), String> {
        match item {
            ast::Item::Contract(mut contract) => {
                for member in &mut contract.items {
                    if let ast::AssociatedItem::Function { declaration, .. } = member {
                        declaration.origin = ast::FunctionOrigin::Library;
                    }
                }
                program.contracts.push(*contract);
            }
            ast::Item::Statement(ast::Statement::TypeDeclaration(mut ty)) => {
                use crate::types::RecordAccess;
                let name = ty.name.text.as_str();
                ty.access = if self.immutable.contains(&name) {
                    RecordAccess::Immutable
                } else if self.opaque.contains(&name) {
                    RecordAccess::Private
                } else {
                    RecordAccess::Public
                };
                program.library_types.push(ty)
            }
            ast::Item::Function(mut function) => {
                function.origin = if self.intrinsics.contains(&function.name.text.as_str()) {
                    ast::FunctionOrigin::Intrinsic
                } else if self.private.contains(&function.name.text.as_str()) {
                    ast::FunctionOrigin::LibraryPrivate
                } else {
                    ast::FunctionOrigin::Library
                };
                program.functions.push(function);
            }
            _ => {
                return Err(format!(
                    "{}: expected a standard function or type declaration",
                    self.path
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn parse_library_file(
    sources: &mut SourceFiles,
    path: &str,
    text: &str,
) -> Result<ast::File, String> {
    let file = sources.add(path.into(), None);
    syntax::parse_file(text, file, sources)
}

type ParsedModule = (&'static Module, Result<ast::File, String>);

fn parse_bundled(sources: &mut SourceFiles, explicit: &HashSet<&'static str>) -> Vec<ParsedModule> {
    // Assign IDs before parsing and restore declaration order afterwards.
    // Scheduling must not affect diagnostic order or overload resolution.
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut modules: Vec<_> = MODULES
        .iter()
        .filter(|m| !explicit.contains(m.path))
        .enumerate()
        .map(|(i, m)| (i, m, sources.add(m.path.into(), None)))
        .collect();
    // Start the largest modules first. Workers claim disjoint indices and
    // return owned ASTs. The calling thread also drains the queue if spawning
    // a worker fails.
    modules.sort_unstable_by_key(|(_, m, _)| std::cmp::Reverse(m.source.len()));
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(modules.len())
        .min(6);
    let next = AtomicUsize::new(0);
    let parse = || {
        let mut units = Vec::new();
        while let Some(&(i, m, id)) = modules.get(next.fetch_add(1, Ordering::Relaxed)) {
            units.push((i, (m, syntax::parse_file(m.source, id, sources))));
        }
        units
    };
    let mut units = std::thread::scope(|scope| {
        let tasks: Vec<_> = (1..workers)
            .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, &parse).ok())
            .collect();
        let mut units = parse();
        for task in tasks {
            units.extend(
                task.join()
                    .unwrap_or_else(|err| std::panic::resume_unwind(err)),
            );
        }
        units
    });
    units.sort_unstable_by_key(|(i, _)| *i);
    units.into_iter().map(|(_, unit)| unit).collect()
}

pub(super) fn append(
    program: &mut ast::Program,
    sources: &mut SourceFiles,
    explicit: &HashSet<&'static str>,
    mut tuple_arities: std::collections::BTreeSet<usize>,
) -> Result<(), String> {
    #[cfg(all(test, feature = "profile-hir"))]
    let start = std::time::Instant::now();
    for (module, result) in parse_bundled(sources, explicit) {
        let unit = result?;
        tuple_arities.extend(unit.tuple_arities);
        for item in unit.items {
            module.declare(item, program)?;
        }
    }
    for arity in tuple_arities {
        let path = format!("<stdlib/derive/tuple-{arity}.rusk>");
        let source = tuples::declarations(arity);
        for item in parse_library_file(sources, &path, &source)?.items {
            match item {
                ast::Item::Contract(mut c) => {
                    for item in &mut c.items {
                        if let ast::AssociatedItem::Function { declaration, .. } = item {
                            declaration.origin = ast::FunctionOrigin::Derived;
                        }
                    }
                    program.contracts.push(*c);
                }
                ast::Item::Function(mut function) => {
                    function.origin = ast::FunctionOrigin::Derived;
                    program.functions.push(function);
                }
                _ => unreachable!(),
            }
        }
    }
    #[cfg(all(test, feature = "profile-hir"))]
    super::profile::LIBRARY_NS.set(start.elapsed().as_nanos() as u64);
    Ok(())
}

#[test]
fn every_library_source_is_embedded_or_reached_by_explicit_includes() {
    use std::{
        collections::BTreeSet,
        fs,
        path::{Path, PathBuf},
    };

    fn collect(dir: &Path, paths: &mut BTreeSet<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, paths);
            } else if path.extension().is_some_and(|ext| ext == "rusk") {
                paths.insert(path);
            }
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("lib")
        .canonicalize()
        .unwrap();
    let mut packaged = BTreeSet::new();
    collect(&root, &mut packaged);
    let mut reached = BTreeSet::new();
    let main = root.join("test-prelude.rusk");
    let automatic = super::load("wt 0;", &main).unwrap();
    let paths: Vec<_> = automatic.0.sources.library_paths().collect();
    for module in MODULES {
        assert_eq!(
            paths
                .iter()
                .filter(|p| **p == Path::new(module.path))
                .count(),
            1,
            "{}",
            module.path
        );
        let name = module
            .path
            .strip_prefix("<stdlib/")
            .unwrap()
            .strip_suffix('>')
            .unwrap();
        let file = root.join(name);
        assert_eq!(fs::read_to_string(&file).unwrap(), module.source);
        assert!(reached.insert(file));
    }

    // The standalone graph modules transitively include adjacency and heap helpers.
    let explicit = super::load(
        r#"
        include "collections/fenwick.rusk";
        include "collections/int-dictionary.rusk";
        include "graph/dijkstra.rusk";
        include "graph/tree-queries.rusk";
        include "math/int-basics.rusk";
        wt 0;
    "#,
        &main,
    )
    .unwrap();
    for path in explicit.dependencies().iter().filter(|p| **p != main) {
        assert!(
            reached.insert(path.clone()),
            "duplicate library source: {path:?}"
        );
    }
    assert_eq!(reached, packaged);
}

#[test]
fn visibility_rules_name_real_declarations_once() {
    for module in MODULES {
        let unit =
            parse_library_file(&mut SourceFiles::default(), module.path, module.source).unwrap();
        let mut types = HashSet::new();
        let mut functions = HashSet::new();
        for item in unit.items {
            match item {
                ast::Item::Function(f) => {
                    functions.insert(f.name.text);
                }
                ast::Item::Statement(ast::Statement::TypeDeclaration(t)) => {
                    types.insert(t.name.text);
                }
                ast::Item::Contract(c) => {
                    if let ast::ContractHead::Trait { name, .. } = c.head {
                        assert!(types.insert(name.text));
                    }
                }
                _ => panic!("unexpected declaration in {}", module.path),
            }
        }
        for &name in module.private.iter().chain(module.intrinsics) {
            assert!(
                functions.remove(name),
                "{}: unknown or duplicate function rule {name}",
                module.path
            );
        }
        for &name in module.opaque.iter().chain(module.immutable) {
            assert!(
                types.remove(name),
                "{}: unknown or duplicate type rule {name}",
                module.path
            );
        }
    }
}

#[test]
fn positional_hooks_match_the_standard_integer_index_setters() {
    use crate::hooks::{self, RecordHook};
    let mut sources = SourceFiles::default();
    let mut positional = HashSet::new();
    let mut setters = HashSet::new();
    let mut lengths = HashSet::new();
    for module in MODULES {
        let unit = parse_library_file(&mut sources, module.path, module.source).unwrap();
        for item in unit.items {
            match item {
                ast::Item::Statement(ast::Statement::TypeDeclaration(ty))
                    if matches!(
                        hooks::record(&ty.name.text, ty.name.position, &sources),
                        Some(RecordHook::Array | RecordHook::StaticArray | RecordHook::Positional)
                    ) =>
                {
                    positional.insert(ty.name.text);
                }
                ast::Item::Contract(c) => {
                    let ast::ContractHead::Impl {
                        implemented: Some(tr),
                        target,
                    } = c.head
                    else {
                        continue;
                    };
                    match tr.name.text.as_str() {
                        "IndexSet"
                            if tr.arguments[0].name.text == "Int"
                                && !matches!(target.name.text.as_str(), "Vec" | "Str") =>
                        {
                            setters.insert(target.name.text);
                        }
                        "HasLen" => {
                            lengths.insert(target.name.text);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    assert_eq!(positional, setters);
    assert!(positional.is_subset(&lengths));
    let file = sources.add("user.rusk".into(), Some(String::new()));
    let at = crate::source::Position {
        file,
        line: 1,
        column: 1,
    };
    for name in
        positional
            .iter()
            .map(String::as_str)
            .chain(["Range", "RangeInclusive", "RangeFrom"])
    {
        assert!(hooks::record(name, at, &sources).is_none());
    }
    sources.mark_included_module(file);
    assert_eq!(
        hooks::record("Array", at, &sources),
        Some(RecordHook::Array)
    );
    for name in ["Dict", "OrderedDict", "PersistentArray", "ReadonlySlice"] {
        assert!(hooks::record(name, at, &sources).is_none());
    }
}

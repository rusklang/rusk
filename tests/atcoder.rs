mod support;
use support::Case;

fn check_samples(id: &str, source: &str, fixtures: &str) {
    let catalog: serde_json::Value = serde_json::from_str(fixtures).unwrap();
    let task = &catalog[id];
    let samples = task["samples"].as_array().expect("sample list");
    assert!(!samples.is_empty(), "{id}: no samples");
    let case = Case::new(source);
    for (index, sample) in samples.iter().enumerate() {
        let input = sample["input"].as_str().expect("sample input");
        let expected = sample["output"].as_str().expect("sample output");
        // Compile each solution once, then reuse it for every official sample.
        let out = if index == 0 {
            case.run(input)
        } else {
            case.execute(input)
        };
        assert!(
            out.status.success(),
            "{id} sample {}: {}",
            index + 1,
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "{id} sample {}: {}",
            index + 1,
            String::from_utf8_lossy(&out.stderr)
        );
        let actual = std::str::from_utf8(&out.stdout).expect("UTF-8 output");
        assert_eq!(
            actual.split_whitespace().collect::<Vec<_>>(),
            expected.split_whitespace().collect::<Vec<_>>(),
            "{id} sample {} ({})",
            index + 1,
            task["url"]
        );
    }
}

macro_rules! atcoder {
    ($($directory:literal => [$($id:ident),+];)+) => {
        const TASKS: &[(&str, &str)] = &[$($(($directory, stringify!($id))),+),+];
        $(
            $(
                #[test]
                #[ignore = "AtCoder example, run on demand"]
                fn $id() {
                    check_samples(
                        stringify!($id),
                        include_str!(concat!("../examples/atcoder/", $directory, "/", stringify!($id), ".rusk")),
                        include_str!(concat!("../examples/atcoder/", $directory, "/samples.json")),
                    );
                }
            )+
        )+
    };
}

#[test]
fn sample_catalog_covers_every_solution() {
    use std::{collections::BTreeSet, fs, path::Path};

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/atcoder");
    let registered: BTreeSet<_> = TASKS
        .iter()
        .map(|&(directory, id)| (root.join(directory), id.to_owned()))
        .collect();
    let expected_catalogs: BTreeSet<_> = registered
        .iter()
        .map(|(directory, _)| directory.join("samples.json"))
        .collect();

    let mut sources = BTreeSet::new();
    let mut fixtures = BTreeSet::new();
    let mut catalogs = BTreeSet::new();
    let mut pending = vec![root];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rusk") {
                let id = path.file_stem().unwrap().to_str().unwrap();
                sources.insert((directory.clone(), id.to_owned()));
            } else if path.file_name().is_some_and(|name| name == "samples.json") {
                let catalog: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap())
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                for id in catalog.as_object().expect("sample catalog object").keys() {
                    fixtures.insert((directory.clone(), id.clone()));
                }
                catalogs.insert(path);
            }
        }
    }
    assert_eq!(
        catalogs, expected_catalogs,
        "one catalog per registered contest"
    );
    assert_eq!(
        registered, fixtures,
        "every fixture must have a test in its contest"
    );
    assert_eq!(
        registered, sources,
        "every solution must have a test in its contest"
    );
}

atcoder! {
    "abc/abc050" => [abc050_b];
    "abc/abc079" => [abc079_b];
    "abc/abc080" => [abc080_b];
    "abc/abc081" => [abc081_a, abc081_b];
    "abc/abc083" => [abc083_b];
    "abc/abc084" => [abc084_b];
    "abc/abc085" => [abc085_a, abc085_b];
    "abc/abc086" => [abc086_a, abc086_b];
    "abc/abc087" => [abc087_a, abc087_b];
    "abc/abc088" => [abc088_a, abc088_b];
    "abc/abc089" => [abc089_b];
    "abc/abc090" => [abc090_b];
    "abc/abc092" => [abc092_b];
    "abc/abc094" => [abc094_b];
    "abc/abc095" => [abc095_a, abc095_b];
    "abc/abc096" => [abc096_b];
    "abc/abc097" => [abc097_b];
    "abc/abc098" => [abc098_b];
    "abc/abc099" => [abc099_b];
    "abc/abc100" => [abc100_b];
    "abc/abc111" => [abc111_b];
    "abc/abc120" => [abc120_d];
    "abc/abc125" => [abc125_a];
    "abc/abc132" => [abc132_d];
    "abc/abc134" => [abc134_c];
    "abc/abc136" => [abc136_b];
    "abc/abc141" => [abc141_e];
    "abc/abc143" => [abc143_d];
    "abc/abc145" => [abc145_d];
    "abc/abc146" => [abc146_c];
    "abc/abc163" => [abc163_b, abc163_c];
    "abc/abc174" => [abc174_e];
    "abc/abc175" => [abc175_b];
    "abc/abc176" => [abc176_b];
    "abc/abc177" => [abc177_e];
    "abc/abc178" => [abc178_e];
    "abc/abc179" => [abc179_b, abc179_c];
    "abc/abc180" => [abc180_c];
    "abc/abc181" => [abc181_c];
    "abc/abc184" => [abc184_b];
    "abc/abc185" => [abc185_f];
    "abc/abc186" => [abc186_b, abc186_c];
    "abc/abc187" => [abc187_b];
    "abc/abc188" => [abc188_b];
    "abc/abc190" => [abc190_b];
    "abc/abc191" => [abc191_b];
    "abc/abc192" => [abc192_b];
    "abc/abc193" => [abc193_b];
    "abc/abc194" => [abc194_b, abc194_c];
    "abc/abc196" => [abc196_c];
    "abc/abc199" => [abc199_b];
    "abc/abc200" => [abc200_b];
    "abc/abc202" => [abc202_b];
    "abc/abc205" => [abc205_b];
    "abc/abc206" => [abc206_b, abc206_c];
    "abc/abc208" => [abc208_b];
    "abc/abc211" => [abc211_b];
    "abc/abc213" => [abc213_b, abc213_c];
    "abc/abc214" => [abc214_b];
    "abc/abc215" => [abc215_b];
    "abc/abc217" => [abc217_b, abc217_d, abc217_e];
    "abc/abc220" => [abc220_f];
    "abc/abc221" => [abc221_b];
    "abc/abc226" => [abc226_b];
    "abc/abc227" => [abc227_b];
    "abc/abc228" => [abc228_b];
    "abc/abc229" => [abc229_b];
    "abc/abc231" => [abc231_f];
    "abc/abc232" => [abc232_b];
    "abc/abc233" => [abc233_b];
    "abc/abc235" => [abc235_b];
    "abc/abc236" => [abc236_b];
    "abc/abc237" => [abc237_c];
    "abc/abc238" => [abc238_b];
    "abc/abc239" => [abc239_b];
    "abc/abc240" => [abc240_c];
    "abc/abc241" => [abc241_b];
    "abc/abc244" => [abc244_b];
    "abc/abc247" => [abc247_d];
    "abc/abc248" => [abc248_b];
    "abc/abc249" => [abc249_b];
    "abc/abc250" => [abc250_b];
    "abc/abc252" => [abc252_b];
    "abc/abc256" => [abc256_b];
    "abc/abc257" => [abc257_b];
    "abc/abc258" => [abc258_b];
    "abc/abc261" => [abc261_b];
    "abc/abc263" => [abc263_b];
    "abc/abc265" => [abc265_b];
    "abc/abc271" => [abc271_b];
    "abc/abc272" => [abc272_b];
    "abc/abc280" => [abc280_f];
    "abc/abc285" => [abc285_d];
    "abc/abc289" => [abc289_b];
    "abc/abc293" => [abc293_b];
    "abc/abc294" => [abc294_g];
    "abc/abc305" => [abc305_c];
    "abc/abc320" => [abc320_b];
    "abc/abc330" => [abc330_e];
    "abc/abc332" => [abc332_b];
    "abc/abc340" => [abc340_d];
    "abc/abc373" => [abc373_b, abc373_c];
    "awc/awc0209" => [awc0209_a, awc0209_b, awc0209_c, awc0209_d, awc0209_e];
    "awc/awc0210" => [awc0210_a, awc0210_b, awc0210_c, awc0210_d, awc0210_e];
    "typical90" => [typical90_ac];
}

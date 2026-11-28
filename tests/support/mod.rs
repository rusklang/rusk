use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn reference_backend() -> bool {
    std::env::var_os("RUSK_TEST_NO_OPT").is_some()
}

#[allow(dead_code)]
pub(crate) fn optimization_options() -> impl Iterator<Item = &'static [&'static str]> {
    // The reference suite already adds --no-opt to the default options.
    let modes: [&[&str]; 2] = [&[], &["--no-opt"]];
    modes
        .into_iter()
        .take(if reference_backend() { 1 } else { 2 })
}

pub(crate) struct Case(pub(crate) PathBuf);
impl Case {
    pub(crate) fn new(source: &str) -> Self {
        // Separate sandboxed commands can have identical namespace-local PIDs.
        // Claim a fresh directory atomically; never reuse another test's files.
        let dir = loop {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "rusk-test-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory: {error}"),
            }
        };
        fs::write(dir.join("main.rusk"), source).unwrap();
        Self(dir)
    }
    pub(crate) fn compile(&self) -> Output {
        self.compile_with_options(&[])
    }
    pub(crate) fn compile_with_options(&self, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rusk"))
            .arg("compile")
            .arg(self.0.join("main.rusk"))
            .args(options)
            .args(reference_backend().then_some("--no-opt"))
            .arg("-o")
            .arg(self.0.join("main.cpp"))
            .output()
            .unwrap()
    }
    pub(crate) fn run(&self, input: &str) -> Output {
        self.run_with_options(input, &[])
    }
    pub(crate) fn run_with_options(&self, input: &str, options: &[&str]) -> Output {
        let compiled = if options.is_empty() {
            self.compile()
        } else {
            self.compile_with_options(options)
        };
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let native = Command::new("g++")
            .args(["-std=c++20", "-O2", "-Wall", "-Wextra"])
            .arg(self.0.join("main.cpp"))
            .arg("-o")
            .arg(self.0.join("main"))
            .output()
            .unwrap();
        assert!(
            native.status.success(),
            "{}",
            String::from_utf8_lossy(&native.stderr)
        );
        self.execute(input)
    }
    pub(crate) fn execute(&self, input: &str) -> Output {
        let mut child = Command::new(self.0.join("main"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let written = child.stdin.take().unwrap().write_all(input.as_bytes());
        // Programs may deliberately fail before consuming all supplied input.
        // Preserve their exit status and diagnostics even if stdin closes early.
        let output = child.wait_with_output().unwrap();
        if let Err(error) = written {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
        }
        output
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[allow(dead_code)]
pub(crate) fn assert_output(source: &str, input: &str, expected: &str) {
    let out = Case::new(source).run(input);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, expected.as_bytes());
}

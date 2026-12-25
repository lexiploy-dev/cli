//! Output paths given by an AI agent or by a cloned lexiploy.yml must not leave the project folder.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;

/// Answers every request with one key and one exported file, for as long as the test process lives.
fn api() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 2 {
                line.clear();
            }
            let body = r#"{"keys":[{"name":"menu.play"}],"files":{"en/common.json":{"menu.play":"Play"}}}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

struct Project {
    root: tempfile::TempDir,
    api: String,
}

impl Project {
    fn new(files: &str) -> Project {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("project")).unwrap();
        let project = Project { root, api: api() };
        fs::write(
            project.dir().join("lexiploy.yml"),
            format!("project: shop\nsource_locale: en\nfiles: {files}\n"),
        )
        .unwrap();
        project
    }

    fn dir(&self) -> PathBuf {
        self.root.path().join("project")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lexiploy"));
        command
            .args(args)
            .current_dir(self.dir())
            .env("LEXIPLOY_API", &self.api)
            .env("LEXIPLOY_TOKEN", "test");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Calls one tool of `lexiploy mcp` and returns its result.
    fn tool(&self, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        let mut child = self
            .command(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let call = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        writeln!(child.stdin.take().unwrap(), "{call}").unwrap();
        let mut reply = String::new();
        child.stdout.take().unwrap().read_to_string(&mut reply).unwrap();
        child.wait().unwrap();
        serde_json::from_str::<serde_json::Value>(reply.trim()).unwrap()["result"].clone()
    }

    /// Every file in the temporary folder except lexiploy.yml.
    fn written(&self) -> Vec<String> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                if entry.path().is_dir() {
                    walk(&entry.path(), out);
                } else {
                    out.push(entry.path());
                }
            }
        }
        let mut files = Vec::new();
        walk(self.root.path(), &mut files);
        files
            .iter()
            .map(|p| {
                p.strip_prefix(self.root.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .filter(|p| p != "project/lexiploy.yml")
            .collect()
    }
}

const FILES: &str = "locales/{locale}/{namespace}.json";

#[test]
fn refuses_out_paths_outside_the_project() {
    let project = Project::new(FILES);
    let absolute = project.root.path().join("x.ts");
    for out in [absolute.to_str().unwrap(), "../x.ts", "src/../../x.ts"] {
        assert!(!project.run(&["types", "--out", out]).status.success(), "types {out}");
        assert!(
            !project.run(&["pull", "--to", "po", "--out", out]).status.success(),
            "pull {out}"
        );
        for (tool, arguments) in [
            ("lexiploy_types", serde_json::json!({ "out": out })),
            ("lexiploy_pull", serde_json::json!({ "to": "po", "out": out })),
        ] {
            assert_eq!(project.tool(tool, arguments)["isError"], true, "{tool} {out}");
        }
    }
    assert_eq!(project.written(), Vec::<String>::new());
}

#[test]
fn types_writes_only_typescript() {
    let project = Project::new(FILES);
    for out in ["package.json", ".git/hooks/pre-commit", "src/i18n.js"] {
        assert_eq!(
            project.tool("lexiploy_types", serde_json::json!({ "out": out }))["isError"],
            true,
            "{out}"
        );
    }
    assert_eq!(project.written(), Vec::<String>::new());
    assert!(project.run(&["types"]).status.success());
    assert_eq!(project.written(), ["project/src/i18n.d.ts"]);
}

#[test]
fn refuses_a_files_pattern_outside_the_project() {
    for files in ["../{locale}/{namespace}.json", "/tmp/{locale}/{namespace}.json"] {
        let project = Project::new(files);
        for command in ["pull", "push"] {
            let output = project.run(&[command]);
            assert!(!output.status.success(), "{command} {files}");
            assert!(String::from_utf8_lossy(&output.stderr).contains("inside the project folder"));
        }
        assert_eq!(project.written(), Vec::<String>::new());
        // Commands that do not use the pattern keep working.
        assert!(project.run(&["types"]).status.success(), "types {files}");
        assert!(
            project.run(&["pull", "--to", "po", "--out", "out"]).status.success(),
            "pull --to {files}"
        );
    }
}

#[test]
fn ordinary_paths_still_work() {
    let project = Project::new(FILES);
    assert!(project.run(&["pull"]).status.success());
    assert_eq!(project.written(), ["project/locales/en/common.json"]);
    assert!(project.run(&["pull", "--to", "po", "--out", "out"]).status.success());
    assert!(project.dir().join("out/en/LC_MESSAGES/common.po").exists());
}

#[cfg(unix)]
#[test]
fn does_not_write_through_links_that_leave_the_project() {
    use std::os::unix::fs::symlink;
    let project = Project::new(FILES);
    let outside = project.root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("rc.ts"), "keep").unwrap();
    symlink(&outside, project.dir().join("locales")).unwrap();
    symlink(&outside, project.dir().join("out")).unwrap();
    symlink(outside.join("rc.ts"), project.dir().join("file.ts")).unwrap();
    symlink(outside.join("new.ts"), project.dir().join("dangling.ts")).unwrap();
    for args in [
        &["pull"][..],
        &["pull", "--to", "po", "--out", "out"],
        &["types", "--out", "out/x.ts"],
        &["types", "--out", "file.ts"],
        &["types", "--out", "dangling.ts"],
    ] {
        let output = project.run(args);
        assert!(!output.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("symbolic link"),
            "{args:?}"
        );
    }
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(outside.join("rc.ts")).unwrap(), "keep");

    // A link that stays inside the project is fine.
    fs::create_dir(project.dir().join("real")).unwrap();
    symlink(project.dir().join("real"), project.dir().join("inner")).unwrap();
    assert!(project.run(&["types", "--out", "inner/x.ts"]).status.success());
    assert!(project.dir().join("real/x.ts").exists());
}

use std::fs;
use std::io;
use std::path::Path;

fn lessons_path(repo_root: &Path) -> std::path::PathBuf {
    repo_root.join("docs").join("lessons.md")
}

fn required(value: Option<&str>, name: &str) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() {
        eprintln!("ERROR: --{name} requires a value.");
        None
    } else {
        Some(value.to_string())
    }
}

pub fn lesson_list(repo_root: &Path) -> i32 {
    let path = lessons_path(repo_root);
    match fs::read_to_string(&path) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            println!("No lessons file exists: docs/lessons.md");
            0
        }
        Err(error) => {
            eprintln!("ERROR: failed to read {}: {error}", path.display());
            1
        }
    }
}

pub fn lesson_add(repo_root: &Path, args: &[String]) -> i32 {
    let mut symptom = None;
    let mut assumption = None;
    let mut check = None;
    let mut test = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--symptom" => {
                symptom = args.get(i + 1).map(String::as_str);
                i += 2;
            }
            "--assumption" => {
                assumption = args.get(i + 1).map(String::as_str);
                i += 2;
            }
            "--check" => {
                check = args.get(i + 1).map(String::as_str);
                i += 2;
            }
            "--test" => {
                test = args.get(i + 1).map(String::as_str);
                i += 2;
            }
            "-h" | "--help" => {
                println!("USAGE: agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>");
                return 0;
            }
            other => {
                eprintln!("ERROR: unknown lesson argument: {other}");
                return 2;
            }
        }
    }
    let Some(symptom) = required(symptom, "symptom") else {
        return 2;
    };
    let Some(assumption) = required(assumption, "assumption") else {
        return 2;
    };
    let Some(check) = required(check, "check") else {
        return 2;
    };
    let Some(test) = required(test, "test") else {
        return 2;
    };

    let path = lessons_path(repo_root);
    if let Some(parent) = path.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            eprintln!("ERROR: failed to create {}: {error}", parent.display());
            return 1;
        }
    }
    let mut text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            "# Lessons and Known Mistakes\n\n".to_string()
        }
        Err(error) => {
            eprintln!("ERROR: failed to read {}: {error}", path.display());
            return 1;
        }
    };
    if text.trim().is_empty() {
        text = "# Lessons and Known Mistakes\n\n".to_string();
    }
    text.push_str(&format!(
        "## Lesson\n\n- Symptom: {symptom}\n- Wrong assumption: {assumption}\n- Required check: {check}\n- Regression test: {test}\n\n"
    ));
    if let Err(error) = fs::write(&path, text) {
        eprintln!("ERROR: failed to write {}: {error}", path.display());
        return 1;
    }
    println!("Recorded lesson: docs/lessons.md");
    0
}

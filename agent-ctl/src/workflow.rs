use graph::Workflow;
use serde::Deserialize;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub mod card_graph;
pub mod card_resolver;
mod graph;
pub mod migration;
pub mod resolver;
pub mod write;

static INSTANCE_FILE_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkflowInstance {
    schema_version: u32,
    workflow_id: String,
    workflow_revision: String,
    definition_sha256: String,
    current: String,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let action = args.first().map(String::as_str).unwrap_or("");
    let expected_args = match action {
        "validate" | "show" => 2,
        "start" | "status" => 3,
        "transition" => 4,
        _ => {
            return Err(
                "usage: agent-ctl workflow <validate|show|start|status|transition> <DEFINITION> [INSTANCE] [TO]"
                    .into(),
            )
        }
    };
    if args.len() != expected_args {
        return Err(format!(
            "usage: agent-ctl workflow {action} <DEFINITION>{}",
            match action {
                "start" | "status" => " <INSTANCE>",
                "transition" => " <INSTANCE> <TO>",
                _ => "",
            }
        ));
    }

    let path = Path::new(&args[1]);
    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let workflow =
        Workflow::validate(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    match action {
        "validate" => println!(
            "Workflow {} revision {} is valid.",
            workflow.id, workflow.revision
        ),
        "show" => show(&workflow),
        "start" => start(&workflow, &text, Path::new(&args[2]))?,
        "status" => {
            let instance = load_instance(&workflow, &text, Path::new(&args[2]))?;
            println!(
                "Workflow instance {} (revision {}): {}",
                instance.workflow_id, instance.workflow_revision, instance.current
            );
        }
        "transition" => {
            transition(&workflow, &text, Path::new(&args[2]), &args[3])?;
        }
        _ => unreachable!("command checked above"),
    }
    Ok(())
}

fn show(workflow: &Workflow) {
    println!("Workflow: {} (revision {})", workflow.id, workflow.revision);
    println!("Initial: {}", workflow.initial);
    println!("States:");
    for state in &workflow.states {
        println!("  {}: {} ({:?})", state.id, state.label, state.category);
    }
    println!("Transitions:");
    for transition in &workflow.transitions {
        println!("  {} -> {}", transition.from, transition.to);
        for step in &transition.steps {
            println!("    - {step}");
        }
    }
    println!("Steps are instructions only; conditions and approvals are not enforced.");
}

fn definition_sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn start(workflow: &Workflow, definition: &str, path: &Path) -> Result<(), String> {
    let instance = WorkflowInstance {
        schema_version: 1,
        workflow_id: workflow.id.clone(),
        workflow_revision: workflow.revision.clone(),
        definition_sha256: definition_sha256(definition),
        current: workflow.initial.clone(),
    };
    let contents = toml::to_string(&instance)
        .map_err(|error| format!("failed to encode instance: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("failed to create instance {}: {error}", path.display()))?;
    if let Err(error) = file
        .write_all(contents.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let cleanup = fs::remove_file(path).err();
        let detail = cleanup
            .map(|cleanup| format!("{error}; failed to remove partial instance: {cleanup}"))
            .unwrap_or_else(|| error.to_string());
        return Err(format!(
            "failed to write instance {}: {detail}",
            path.display()
        ));
    }
    println!(
        "Started workflow {} (revision {}) at state {} in {}.",
        workflow.id,
        workflow.revision,
        workflow.initial,
        path.display()
    );
    Ok(())
}

fn load_instance(
    workflow: &Workflow,
    definition: &str,
    path: &Path,
) -> Result<WorkflowInstance, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("failed to read instance {}: {error}", path.display()))?;
    let instance: WorkflowInstance = toml::from_str(&contents)
        .map_err(|error| format!("invalid workflow instance {}: {error}", path.display()))?;
    if instance.schema_version != 1 {
        return Err(format!(
            "unsupported workflow instance schema version {}; expected 1",
            instance.schema_version
        ));
    }
    if instance.workflow_id != workflow.id || instance.workflow_revision != workflow.revision {
        return Err(format!(
            "workflow instance {} belongs to {} revision {}, not {} revision {}",
            path.display(),
            instance.workflow_id,
            instance.workflow_revision,
            workflow.id,
            workflow.revision
        ));
    }
    if instance.definition_sha256 != definition_sha256(definition) {
        return Err(format!(
            "workflow definition changed since instance {} was started; start a new instance or migrate it explicitly",
            path.display()
        ));
    }
    if !workflow
        .states
        .iter()
        .any(|state| state.id == instance.current)
    {
        return Err(format!(
            "workflow instance {} has unknown current state {:?}",
            path.display(),
            instance.current
        ));
    }
    Ok(instance)
}

fn transition(
    workflow: &Workflow,
    definition: &str,
    path: &Path,
    target: &str,
) -> Result<(), String> {
    let mut instance = load_instance(workflow, definition, path)?;
    workflow
        .check_transition(&instance.current, target)
        .map_err(|error| error.to_string())?;
    let previous = instance.current.clone();
    instance.current = target.to_string();
    let contents = toml::to_string(&instance)
        .map_err(|error| format!("failed to encode instance: {error}"))?;
    write_instance_atomic(path, &contents)?;
    println!(
        "Transitioned workflow {}: {} -> {}.",
        workflow.id, previous, instance.current
    );
    Ok(())
}

fn write_instance_atomic(target: &Path, contents: &str) -> Result<(), String> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("workflow-instance");
    let (temp, mut file) = (0..100)
        .find_map(|_| {
            let nonce = INSTANCE_FILE_NONCE.fetch_add(1, Ordering::Relaxed);
            let temp = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
            match OpenOptions::new().write(true).create_new(true).open(&temp) {
                Ok(file) => Some(Ok((temp, file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(format!(
                    "failed to create temporary instance file {}: {error}",
                    temp.display()
                ))),
            }
        })
        .unwrap_or_else(
            || Err("failed to allocate a unique temporary instance file".to_string()),
        )?;

    if let Err(error) = file
        .write_all(contents.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let cleanup = fs::remove_file(&temp).err();
        let detail = cleanup
            .map(|cleanup| format!("{error}; failed to remove temporary file: {cleanup}"))
            .unwrap_or_else(|| error.to_string());
        return Err(format!("failed to write temporary instance file: {detail}"));
    }

    if let Some(perms) = fs::symlink_metadata(target)
        .ok()
        .filter(|metadata| !metadata.file_type().is_symlink())
        .map(|metadata| metadata.permissions())
    {
        if let Err(error) = fs::set_permissions(&temp, perms) {
            let cleanup = fs::remove_file(&temp).err();
            let detail = cleanup
                .map(|cleanup| format!("{error}; failed to remove temporary file: {cleanup}"))
                .unwrap_or_else(|| error.to_string());
            return Err(format!(
                "failed to preserve instance permissions for {}: {detail}",
                target.display()
            ));
        }
    }

    if let Err(error) = fs::rename(&temp, target) {
        let cleanup = fs::remove_file(&temp).err();
        let detail = cleanup
            .map(|cleanup| format!("{error}; failed to remove temporary file: {cleanup}"))
            .unwrap_or_else(|| error.to_string());
        return Err(format!(
            "failed to replace instance {}: {detail}",
            target.display()
        ));
    }
    Ok(())
}

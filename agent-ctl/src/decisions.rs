use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const JOURNAL_PATH: &str = "docs/decisions.md";
const COUNTER_PATH: &str = ".github/decision-sequence.toml";
const LOCK_PATH: &str = ".github/decision.lock";
const JOURNAL_HEADER: [&str; 7] = [
    "ID",
    "Date",
    "Status",
    "Decision",
    "Rationale",
    "Rejected Alternative",
    "Superseded By",
];
const JOURNAL_SEPARATOR: &str = "| --- | --- | --- | --- | --- | --- | --- |";
const STATUSES: [&str; 5] = ["proposed", "accepted", "rejected", "superseded", "unknown"];
const LEGACY_ENGLISH_HEADER: [&str; 4] = ["Date", "Decision", "Rationale", "Rejected Alternative"];
const LEGACY_UKRAINIAN_HEADER: [&str; 4] = ["Дата", "Рішення", "Чому обрано", "Що відхилили"];
static LOCK_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
struct TableRow {
    line: usize,
    cells: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedTable {
    start: usize,
    end: usize,
    rows: Vec<TableRow>,
}

#[derive(Debug, Clone)]
struct JournalRecord {
    id: String,
    status: String,
    superseded_by: String,
}

struct ExternalIndex {
    ids: BTreeMap<String, String>,
    records: Vec<JournalRecord>,
    snapshot_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MigrationPlan {
    version: u32,
    source_path: String,
    source_identity: String,
    source_sha256: String,
    archive_snapshot_sha256: String,
    records: Vec<MigrationRecord>,
    #[serde(default)]
    apply_log: Option<ApplyLog>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MigrationRecord {
    source_row: usize,
    id: String,
    date: String,
    title: String,
    rationale: String,
    rejected_alternative: String,
    superseded_by: String,
    status: String,
    reviewed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct ApplyLogEnvelope {
    apply_log: ApplyLog,
}

#[derive(Debug, Serialize, Deserialize)]
struct ApplyLog {
    outcome: String,
    error: String,
    records: Vec<ApplyRecordLog>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ApplyRecordLog {
    source_row: usize,
    id: String,
    outcome: String,
    error: String,
}

struct LockGuard {
    path: PathBuf,
    token: Vec<u8>,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        if fs::read(&self.path).is_ok_and(|contents| contents == self.token) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("failed to read {}: {error}", path.display()))
}

fn require_regular_file_or_missing(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "refusing to use symlinked decision path {}",
            path.display()
        )),
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(format!(
            "decision path {} exists but is not a regular file",
            path.display()
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to inspect {}: {error}", path.display())),
    }
}

fn require_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "refusing symlinked decision directory {}",
            path.display()
        )),
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "decision directory {} is not a directory",
            path.display()
        )),
        Err(error) => Err(format!("failed to inspect {}: {error}", path.display())),
    }
}

fn read_utf8(path: &Path) -> Result<(Vec<u8>, String), String> {
    require_regular_file_or_missing(path)?;
    let bytes = read_bytes(path)?;
    let text = String::from_utf8(bytes.clone())
        .map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    Ok((bytes, text))
}

fn exact_path(root: &Path, relative: &str) -> PathBuf {
    root.join(relative)
}

fn safe_local_path(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw);
    if raw.trim().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "plan path must be a repository-relative path without '.' or '..': {raw}"
        ));
    }
    let normalized = raw.replace('\\', "/").to_ascii_lowercase();
    if [
        JOURNAL_PATH,
        COUNTER_PATH,
        LOCK_PATH,
        "docs/archive",
        "docs/adr",
    ]
    .iter()
    .any(|reserved| normalized == *reserved || normalized.starts_with(&format!("{reserved}/")))
    {
        return Err(format!(
            "reserved decision path cannot be a migration plan: {raw}"
        ));
    }
    require_directory(root)?;
    let components: Vec<_> = path.components().collect();
    let mut current = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        current.push(component.as_os_str());
        let last = index + 1 == components.len();
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "refusing symlinked migration plan path {}",
                    current.display()
                ))
            }
            Ok(metadata) if last && metadata.is_file() => {}
            Ok(metadata) if !last && metadata.is_dir() => {}
            Ok(_) => {
                return Err(format!(
                    "migration plan path component {} has the wrong file type",
                    current.display()
                ))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && last => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(format!(
                    "migration plan parent directory {} does not exist",
                    current.display()
                ))
            }
            Err(error) => {
                return Err(format!(
                    "failed to inspect migration plan path {}: {error}",
                    current.display()
                ))
            }
        }
    }
    Ok(current)
}

fn acquire_lock(root: &Path) -> Result<LockGuard, String> {
    require_directory(&root.join(".github"))?;
    let path = exact_path(root, LOCK_PATH);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!(
                    "decision operation is locked in this worktree by {}; this lock does not coordinate linked worktrees. If no operation is running, inspect and remove this stale lock manually",
                    path.display()
                )
            } else {
                format!("failed to create decision lock {}: {error}", path.display())
            }
        })?;
    let token = format!(
        "agent-ctl decision lock:{}:{}:{}\n",
        std::process::id(),
        LOCK_NONCE.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
    .into_bytes();
    if let Err(error) = file.write_all(&token).and_then(|_| file.sync_all()) {
        if fs::read(&path).is_ok_and(|contents| contents == token) {
            let _ = fs::remove_file(&path);
        }
        return Err(format!(
            "failed to initialize decision lock {}: {error}",
            path.display()
        ));
    }
    Ok(LockGuard { path, token })
}

fn parse_counter_text(text: &str, path: &Path) -> Result<u64, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() != 1 {
        return Err(format!(
            "{} must contain exactly one `next_id = N` line",
            path.display()
        ));
    }
    let Some(value) = lines[0].strip_prefix("next_id = ") else {
        return Err(format!(
            "{} is corrupt; expected exactly `next_id = N`",
            path.display()
        ));
    };
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "{} is corrupt; next_id must be a positive integer",
            path.display()
        ));
    }
    let next_id = value
        .parse::<u64>()
        .map_err(|_| format!("{} has an out-of-range next_id", path.display()))?;
    if next_id == 0 {
        return Err(format!(
            "{} next_id must be greater than zero",
            path.display()
        ));
    }
    Ok(next_id)
}

fn read_counter(root: &Path) -> Result<(Vec<u8>, u64), String> {
    require_directory(&root.join(".github"))?;
    let path = exact_path(root, COUNTER_PATH);
    let (bytes, text) = read_utf8(&path)?;
    let next_id = parse_counter_text(&text, &path)?;
    Ok((bytes, next_id))
}

fn read_existing_counter(root: &Path) -> Result<Option<(Vec<u8>, u64)>, String> {
    require_directory(&root.join(".github"))?;
    let path = exact_path(root, COUNTER_PATH);
    require_regular_file_or_missing(&path)?;
    match fs::read(&path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
            let next_id = parse_counter_text(&text, &path)?;
            Ok(Some((bytes, next_id)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("failed to read {}: {error}", path.display())),
    }
}

fn format_id(number: u64) -> String {
    format!("D-{number:03}")
}

fn parse_id(id: &str) -> Result<u64, String> {
    let digits = id
        .strip_prefix("D-")
        .ok_or_else(|| format!("invalid decision ID {id:?}; expected D-NNN"))?;
    if digits.len() < 3 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid decision ID {id:?}; expected D-NNN"));
    }
    let value = digits
        .parse::<u64>()
        .map_err(|_| format!("decision ID {id:?} is out of range"))?;
    if value == 0 || format_id(value) != id {
        return Err(format!("decision ID {id:?} is not in canonical D-NNN form"));
    }
    Ok(value)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = value[..4].parse::<u32>().unwrap_or(0);
    let month = value[5..7].parse::<u32>().unwrap_or(0);
    let day = value[8..10].parse::<u32>().unwrap_or(0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn validate_field(value: &str, label: &str, required: bool) -> Result<(), String> {
    if required && value.trim().is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    if value.contains(['\r', '\n']) || value.chars().any(char::is_control) {
        return Err(format!(
            "{label} must be a single line without control characters"
        ));
    }
    parse_table_row(&format!("| {} |", escape_table_cell(value)))?
        .ok_or_else(|| format!("{label} is not a supported Markdown table cell"))?;
    Ok(())
}

fn parse_table_row(line: &str) -> Result<Option<Vec<String>>, String> {
    let trimmed = line.trim();
    if !trimmed.contains('|') {
        return Ok(None);
    }
    let mut start = 0;
    let mut end = trimmed.len();
    if trimmed.as_bytes().first() == Some(&b'|') {
        start += 1;
    }
    if trimmed.as_bytes().last() == Some(&b'|') {
        end -= 1;
    }
    if start > end {
        return Err("empty Markdown table row".to_string());
    }

    let bytes = trimmed.as_bytes();
    let mut separators = Vec::new();
    let mut code_ticks = 0usize;
    let mut slash_run = 0usize;
    let mut index = start;
    while index < end {
        let byte = bytes[index];
        if byte == b'\\' {
            slash_run += 1;
            index += 1;
            continue;
        }
        if byte == b'`' {
            let mut tick_end = index + 1;
            while tick_end < end && bytes[tick_end] == b'`' {
                tick_end += 1;
            }
            let tick_count = tick_end - index;
            if slash_run % 2 == 0 {
                if code_ticks == 0 {
                    code_ticks = tick_count;
                } else if code_ticks == tick_count {
                    code_ticks = 0;
                }
            }
            slash_run = 0;
            index = tick_end;
            continue;
        }
        if byte == b'|' && slash_run % 2 == 0 && code_ticks == 0 {
            separators.push(index);
        }
        slash_run = 0;
        index += 1;
    }
    if code_ticks != 0 {
        return Err("unclosed inline-code span in Markdown table row".to_string());
    }

    let mut cells = Vec::with_capacity(separators.len() + 1);
    let mut cell_start = start;
    for separator in separators {
        cells.push(trimmed[cell_start..separator].trim().to_string());
        cell_start = separator + 1;
    }
    cells.push(trimmed[cell_start..end].trim().to_string());
    Ok(Some(cells))
}

fn is_separator(cells: &[String], expected: usize) -> bool {
    cells.len() == expected
        && cells.iter().all(|cell| {
            let value = cell.trim();
            let value = value
                .strip_prefix(':')
                .unwrap_or(value)
                .strip_suffix(':')
                .unwrap_or_else(|| value.strip_prefix(':').unwrap_or(value));
            value.len() >= 3 && value.bytes().all(|byte| byte == b'-')
        })
}

fn normalized_header(cells: &[String]) -> Vec<String> {
    cells
        .iter()
        .map(|cell| cell.trim().to_ascii_lowercase())
        .collect()
}

fn matches_header(cells: &[String], expected: &[&str]) -> bool {
    if expected.len() == JOURNAL_HEADER.len()
        && expected
            .iter()
            .zip(JOURNAL_HEADER.iter())
            .all(|(left, right)| left == right)
    {
        return cells
            .iter()
            .map(|cell| cell.trim())
            .eq(expected.iter().copied());
    }
    normalized_header(cells)
        == expected
            .iter()
            .map(|value| value.to_ascii_lowercase())
            .collect::<Vec<_>>()
}

fn line_slices(text: &str) -> Vec<(usize, usize, &str)> {
    let mut result = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        let content = line
            .strip_suffix('\n')
            .unwrap_or(line)
            .strip_suffix('\r')
            .unwrap_or(line.strip_suffix('\n').unwrap_or(line));
        result.push((offset, end, content));
        offset = end;
    }
    if text.is_empty() {
        return result;
    }
    if !text.ends_with('\n') {
        return result;
    }
    result
}

fn find_table(text: &str, expected: &[&str]) -> Result<ParsedTable, String> {
    let lines = line_slices(text);
    let mut matches = Vec::new();
    for index in 0..lines.len().saturating_sub(1) {
        let Ok(Some(header)) = parse_table_row(lines[index].2) else {
            continue;
        };
        let Ok(Some(separator)) = parse_table_row(lines[index + 1].2) else {
            continue;
        };
        let valid_separator = if expected.len() == JOURNAL_HEADER.len()
            && expected
                .iter()
                .zip(JOURNAL_HEADER.iter())
                .all(|(left, right)| left == right)
        {
            separator.len() == JOURNAL_HEADER.len()
                && separator.iter().all(|cell| cell.trim() == "---")
        } else {
            is_separator(&separator, expected.len())
        };
        if matches_header(&header, expected) && valid_separator {
            matches.push(index);
        }
    }
    if matches.len() != 1 {
        return Err(format!(
            "expected exactly one supported Markdown table with headers {}, found {}",
            expected.join(" | "),
            matches.len()
        ));
    }
    let header_index = matches[0];
    let mut rows = Vec::new();
    let mut end = lines[header_index + 1].1;
    let mut index = header_index + 2;
    while index < lines.len() {
        let line = lines[index].2;
        if line.trim().is_empty() {
            break;
        }
        let Some(cells) = parse_table_row(line)? else {
            break;
        };
        if cells.len() != expected.len() {
            return Err(format!(
                "line {} has {} cells; expected {}",
                index + 1,
                cells.len(),
                expected.len()
            ));
        }
        if cells.iter().all(String::is_empty) {
            return Err(format!("line {} is an empty table row", index + 1));
        }
        rows.push(TableRow {
            line: index + 1,
            cells,
        });
        end = lines[index].1;
        index += 1;
    }
    Ok(ParsedTable {
        start: lines[header_index].0,
        end,
        rows,
    })
}

fn try_find_modern_table(text: &str) -> Result<Option<ParsedTable>, String> {
    match find_table(text, &JOURNAL_HEADER) {
        Ok(table) => Ok(Some(table)),
        Err(error) if table_not_found(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn table_not_found(error: &str) -> bool {
    error.starts_with("expected exactly one supported Markdown table")
        && error.ends_with(", found 0")
}

fn find_legacy_table(text: &str) -> Result<(ParsedTable, bool), String> {
    let english = find_table(text, &LEGACY_ENGLISH_HEADER);
    let ukrainian = find_table(text, &LEGACY_UKRAINIAN_HEADER);
    match (english, ukrainian) {
        (Ok(table), Err(error)) if table_not_found(&error) => Ok((table, false)),
        (Err(error), Ok(table)) if table_not_found(&error) => Ok((table, true)),
        (Ok(_), Ok(_)) => Err("more than one supported legacy decision table exists".to_string()),
        (english, ukrainian) => Err(format!(
            "cannot identify one supported legacy decision table (English: {}; Ukrainian: {})",
            english
                .err()
                .unwrap_or_else(|| "found one table".to_string()),
            ukrainian
                .err()
                .unwrap_or_else(|| "found one table".to_string())
        )),
    }
}

fn parse_journal(text: &str) -> Result<(ParsedTable, Vec<JournalRecord>), String> {
    let table = try_find_modern_table(text)?
        .ok_or_else(|| "missing modern decision journal table".to_string())?;
    let mut records = Vec::new();
    let mut ids = BTreeSet::new();
    for row in &table.rows {
        let id = row.cells[0].clone();
        parse_id(&id).map_err(|error| format!("line {}: {error}", row.line))?;
        if !ids.insert(id.clone()) {
            return Err(format!("line {}: duplicate decision ID {id}", row.line));
        }
        let date = &row.cells[1];
        if !valid_date(date) {
            return Err(format!("line {}: invalid date {date:?}", row.line));
        }
        let status = &row.cells[2];
        if !STATUSES.contains(&status.as_str()) {
            return Err(format!(
                "line {}: invalid status {status:?}; expected {}",
                row.line,
                STATUSES.join(", ")
            ));
        }
        for (index, label) in [
            "decision",
            "rationale",
            "rejected alternative",
            "superseded by",
        ]
        .iter()
        .enumerate()
        {
            validate_field(&row.cells[index + 3], label, false)
                .map_err(|error| format!("line {}: {error}", row.line))?;
        }
        let superseded_by = match row.cells[6].as_str() {
            "—" => String::new(),
            value => value.to_string(),
        };
        records.push(JournalRecord {
            id,
            status: status.clone(),
            superseded_by,
        });
    }
    for record in &records {
        if record.status == "superseded" && record.superseded_by.is_empty() {
            return Err(format!(
                "{} is superseded but has no Superseded By target",
                record.id
            ));
        }
        if !record.superseded_by.is_empty() {
            if record.status != "superseded" {
                return Err(format!(
                    "{} has a Superseded By target but is not superseded",
                    record.id
                ));
            }
            parse_id(&record.superseded_by).map_err(|error| {
                format!("{} has invalid Superseded By reference: {error}", record.id)
            })?;
            if record.superseded_by == record.id {
                return Err(format!("{} cannot supersede itself", record.id));
            }
        }
    }
    Ok((table, records))
}

fn contains_decision_id_token(text: &str) -> bool {
    text.match_indices("D-").any(|(start, _)| {
        let digits = text[start + 2..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        digits >= 3
    })
}

fn parse_adr_record(text: &str, path: &Path) -> Result<Option<JournalRecord>, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        if contains_decision_id_token(text) {
            return Err(format!(
                "ADR file {} contains a D-NNN token without recognized frontmatter; cannot safely identify its record or references",
                path.display()
            ));
        }
        return Ok(None);
    }

    let mut frontmatter = Vec::new();
    let mut closed = false;
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        frontmatter.push(line);
    }
    if !closed {
        return Err(format!(
            "ADR file {} has opening frontmatter but no closing `---`",
            path.display()
        ));
    }

    let has_id = frontmatter
        .iter()
        .any(|line| line.trim_start().starts_with("id:"));
    let has_relation = frontmatter
        .iter()
        .any(|line| line.trim_start().starts_with("superseded_by:"));
    if !has_id {
        let metadata = frontmatter.join("\n");
        if has_relation || contains_decision_id_token(&metadata) {
            return Err(format!(
                "ADR file {} has decision-ID metadata without an `id` field",
                path.display()
            ));
        }
        if contains_decision_id_token(text) {
            return Err(format!(
                "ADR file {} contains a D-NNN token outside recognized decision metadata",
                path.display()
            ));
        }
        return Ok(None);
    }

    let mut fields = BTreeMap::new();
    for line in frontmatter {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(':').ok_or_else(|| {
            format!(
                "ADR file {} has unsupported frontmatter line {line:?}",
                path.display()
            )
        })?;
        let key = key.trim();
        let value = value.trim();
        if !["id", "date", "status", "superseded_by"].contains(&key) {
            return Err(format!(
                "ADR file {} has unsupported decision frontmatter key {key:?}",
                path.display()
            ));
        }
        if value.is_empty() || value.starts_with(['\'', '"']) {
            return Err(format!(
                "ADR file {} field {key:?} must use a nonempty plain scalar",
                path.display()
            ));
        }
        if fields.insert(key.to_string(), value.to_string()).is_some() {
            return Err(format!(
                "ADR file {} repeats frontmatter key {key:?}",
                path.display()
            ));
        }
    }
    if fields.len() != 4
        || !["id", "date", "status", "superseded_by"]
            .iter()
            .all(|key| fields.contains_key(*key))
    {
        return Err(format!(
            "ADR file {} must define exactly id, date, status, and superseded_by",
            path.display()
        ));
    }

    let id = fields["id"].clone();
    parse_id(&id).map_err(|error| format!("{}: {error}", path.display()))?;
    let date = &fields["date"];
    if !valid_date(date) {
        return Err(format!(
            "ADR file {} has invalid date {date:?}",
            path.display()
        ));
    }
    let status = &fields["status"];
    if !STATUSES.contains(&status.as_str()) {
        return Err(format!(
            "ADR file {} has invalid status {status:?}",
            path.display()
        ));
    }
    let superseded_by = match fields["superseded_by"].as_str() {
        "null" | "~" => String::new(),
        value => {
            parse_id(value).map_err(|error| format!("{}: {error}", path.display()))?;
            value.to_string()
        }
    };
    if status == "superseded" && superseded_by.is_empty() {
        return Err(format!(
            "ADR {} is superseded but has no superseded_by target",
            id
        ));
    }
    if superseded_by == id {
        return Err(format!("ADR {id} cannot supersede itself"));
    }
    if status != "superseded" && !superseded_by.is_empty() {
        return Err(format!(
            "ADR {} has superseded_by but status is not superseded",
            id
        ));
    }
    Ok(Some(JournalRecord {
        id,
        status: status.clone(),
        superseded_by,
    }))
}

fn markdown_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("failed to read {}: {error}", directory.display()))?;
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|error| format!("failed to enumerate {}: {error}", directory.display()))?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
            if kind.is_symlink() {
                return Err(format!(
                    "cannot safely enumerate symlink in decision archive scope: {}",
                    path.display()
                ));
            }
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case("md"))
            {
                paths.push(path);
            }
        }
        files.extend(paths);
    }
    files.sort();
    Ok(files)
}

fn is_supported_legacy_table(text: &str) -> bool {
    find_legacy_table(text).is_ok()
}

fn canonical_directory_key(path: &Path) -> Result<String, String> {
    let canonical = fs::canonicalize(path).map_err(|error| {
        format!(
            "failed to canonicalize ADR scope {}: {error}",
            path.display()
        )
    })?;
    let key = canonical.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        Ok(key.to_ascii_lowercase())
    } else {
        Ok(key)
    }
}

fn append_adr_scope(
    root: &Path,
    relative: &str,
    seen_directories: &mut BTreeSet<String>,
    sources: &mut Vec<(PathBuf, bool)>,
) -> Result<(), String> {
    let path = root.join(relative);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "cannot safely enumerate symlink in ADR scope: {}",
            path.display()
        )),
        Ok(metadata) if metadata.is_dir() => {
            let key = canonical_directory_key(&path)?;
            if seen_directories.insert(key) {
                sources.extend(markdown_files(&path)?.into_iter().map(|file| (file, false)));
            }
            Ok(())
        }
        Ok(_) => Err(format!("ADR scope {} is not a directory", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "failed to inspect ADR scope {}: {error}",
            path.display()
        )),
    }
}

fn archive_sources(root: &Path) -> Result<Vec<(PathBuf, bool)>, String> {
    let mut sources = Vec::new();
    let archive_root = root.join("docs").join("archive");
    match fs::symlink_metadata(&archive_root) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(format!(
                "refusing symlinked decision archive directory {}",
                archive_root.display()
            ))
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(format!(
                "decision archive path {} is not a directory",
                archive_root.display()
            ))
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "failed to inspect archive path {}: {error}",
                archive_root.display()
            ))
        }
    }
    match fs::read_dir(&archive_root) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|error| {
                    format!("failed to enumerate {}: {error}", archive_root.display())
                })?;
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name == "tasks" {
                    continue;
                }
                let file_type = entry
                    .file_type()
                    .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
                if file_type.is_symlink() {
                    return Err(format!(
                        "cannot safely enumerate symlink in archive scope: {}",
                        path.display()
                    ));
                }
                if name.contains("decision") || name == "adr" {
                    if file_type.is_dir() {
                        sources.extend(markdown_files(&path)?.into_iter().map(|file| (file, true)));
                    } else if file_type.is_file()
                        && path
                            .extension()
                            .and_then(|value| value.to_str())
                            .is_some_and(|value| value.eq_ignore_ascii_case("md"))
                    {
                        sources.push((path, true));
                    }
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "failed to inspect archive path {}: {error}",
                archive_root.display()
            ))
        }
    }
    let mut seen_adr_directories = BTreeSet::new();
    for relative in ["docs/adr", "docs/ADR"] {
        append_adr_scope(root, relative, &mut seen_adr_directories, &mut sources)?;
    }
    sources.sort_by(|left, right| left.0.cmp(&right.0));
    sources.dedup_by(|left, right| left.0 == right.0);
    Ok(sources)
}

fn collect_external_ids(root: &Path) -> Result<ExternalIndex, String> {
    require_directory(&root.join("docs"))?;
    let sources = archive_sources(root)?;
    let mut ids = BTreeMap::new();
    let mut archive_records = Vec::new();
    let mut snapshot = Sha256::new();
    for (path, strict) in sources {
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("archive source {} escaped repository root", path.display()))?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        let (bytes, text) = read_utf8(&path)?;
        snapshot.update(relative.as_bytes());
        snapshot.update([0]);
        snapshot.update(&bytes);
        snapshot.update([0]);

        let mut records_from_file = Vec::new();
        if try_find_modern_table(&text)?.is_some() {
            let (table, records) =
                parse_journal(&text).map_err(|error| format!("{}: {error}", path.display()))?;
            for (row, record) in table.rows.iter().zip(&records) {
                let id = record.id.clone();
                if let Some(previous) = ids.insert(id.clone(), relative.clone()) {
                    return Err(format!(
                        "duplicate archived decision ID {id} in {previous} and {relative} (row {})",
                        row.line
                    ));
                }
            }
            records_from_file = records;
        } else if is_supported_legacy_table(&text) {
            continue;
        } else if let Some(record) = parse_adr_record(&text, &path)? {
            if let Some(previous) = ids.insert(record.id.clone(), relative.clone()) {
                return Err(format!(
                    "duplicate decision ID {} in {} and {}",
                    record.id, previous, relative
                ));
            }
            records_from_file.push(record);
        } else if strict {
            return Err(format!(
                "unsupported decision archive format in {}; refusing to guess",
                path.display()
            ));
        }
        archive_records.extend(records_from_file);
    }
    Ok(ExternalIndex {
        ids,
        records: archive_records,
        snapshot_sha256: format!("{:x}", snapshot.finalize()),
    })
}

fn max_known_id(
    records: &[JournalRecord],
    external: &BTreeMap<String, String>,
) -> Result<u64, String> {
    let current = records
        .iter()
        .map(|record| parse_id(&record.id))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max()
        .unwrap_or(0);
    let archived = external
        .keys()
        .map(|id| parse_id(id))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max()
        .unwrap_or(0);
    Ok(current.max(archived))
}

fn validate_counter_against_ids(
    next_id: u64,
    records: &[JournalRecord],
    external: &BTreeMap<String, String>,
) -> Result<(), String> {
    let maximum = max_known_id(records, external)?;
    if next_id <= maximum {
        return Err(format!(
            "{COUNTER_PATH} next_id={next_id} is not greater than the highest recorded ID {}",
            format_id(maximum)
        ));
    }
    Ok(())
}

fn load_current_journal(
    root: &Path,
) -> Result<(Vec<u8>, String, ParsedTable, Vec<JournalRecord>), String> {
    require_directory(&root.join("docs"))?;
    let path = exact_path(root, JOURNAL_PATH);
    let (bytes, text) = read_utf8(&path)?;
    let (table, records) =
        parse_journal(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((bytes, text, table, records))
}

fn validate(root: &Path) -> Result<(), String> {
    let _lock = acquire_lock(root)?;
    let (_, _, _, records) = load_current_journal(root)?;
    let external = collect_external_ids(root)?;
    let mut ids = BTreeSet::new();
    for record in &records {
        if !ids.insert(record.id.clone()) {
            return Err(format!("duplicate decision ID {}", record.id));
        }
    }
    for id in external.ids.keys() {
        if !ids.insert(id.clone()) {
            return Err(format!(
                "decision ID {id} is duplicated in an archive or ADR source"
            ));
        }
    }
    validate_cross_references(&records, &external.records, &external.ids)?;
    let (_, next_id) = read_counter(root)?;
    validate_counter_against_ids(next_id, &records, &external.ids)
}

fn validate_references(
    records: &[JournalRecord],
    external: &BTreeMap<String, String>,
) -> Result<(), String> {
    let mut known: BTreeSet<String> = records.iter().map(|record| record.id.clone()).collect();
    known.extend(external.keys().cloned());
    let replacements: BTreeMap<&str, &str> = records
        .iter()
        .filter(|record| !record.superseded_by.is_empty())
        .map(|record| (record.id.as_str(), record.superseded_by.as_str()))
        .collect();
    for record in records {
        if !record.superseded_by.is_empty() && !known.contains(&record.superseded_by) {
            return Err(format!(
                "{} references unresolved decision {}",
                record.id, record.superseded_by
            ));
        }
        let mut visited = BTreeSet::new();
        let mut current = record.id.as_str();
        while let Some(next) = replacements.get(current) {
            if !visited.insert(current) {
                return Err(format!("replacement cycle involving decision {current}"));
            }
            current = next;
        }
    }
    Ok(())
}

fn validate_cross_references(
    active_records: &[JournalRecord],
    external_records: &[JournalRecord],
    external_ids: &BTreeMap<String, String>,
) -> Result<(), String> {
    let mut records = external_records.to_vec();
    records.extend_from_slice(active_records);
    validate_references(&records, external_ids)
}

fn required_option(options: &BTreeMap<String, String>, name: &str) -> Result<String, String> {
    options
        .get(name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("decision add requires nonempty --{name} <TEXT>"))
}

fn parse_add_options(args: &[String]) -> Result<BTreeMap<String, String>, String> {
    let allowed = [
        "--title",
        "--rationale",
        "--rejected",
        "--status",
        "--superseded-by",
    ];
    let mut values = BTreeMap::new();
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        if !allowed.contains(&flag) {
            return Err(format!("unknown decision add argument {flag:?}"));
        }
        let value = args
            .get(index + 1)
            .ok_or_else(|| format!("{flag} requires a value"))?;
        if value.starts_with("--") {
            return Err(format!("{flag} requires a value"));
        }
        if values
            .insert(flag.trim_start_matches("--").to_string(), value.clone())
            .is_some()
        {
            return Err(format!("{flag} was supplied more than once"));
        }
        index += 2;
    }
    for key in ["title", "rationale", "rejected", "status"] {
        required_option(&values, key)?;
    }
    Ok(values)
}

fn utc_date() -> String {
    let days_since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400;
    let z = days_since_epoch as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn escape_table_cell(value: &str) -> String {
    let mut output = Vec::with_capacity(value.len());
    let mut slash_run = 0usize;
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'\\' {
            slash_run += 1;
            output.push(b'\\');
            index += 1;
            continue;
        }
        if byte == b'|' && slash_run % 2 == 0 {
            output.push(b'\\');
        }
        output.push(byte);
        slash_run = 0;
        index += 1;
    }
    String::from_utf8(output).expect("escaping preserves valid UTF-8")
}

fn build_row(cells: &[String]) -> String {
    format!(
        "| {} |\n",
        cells
            .iter()
            .map(|cell| escape_table_cell(cell))
            .collect::<Vec<_>>()
            .join(" | ")
    )
}

fn write_counter_reserved(path: &Path, expected: &[u8], next_id: u64) -> Result<(), String> {
    require_regular_file_or_missing(path)?;
    let current = read_bytes(path)?;
    if current != expected {
        return Err(format!(
            "{} changed during the decision operation; no journal write was attempted",
            path.display()
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|error| {
            format!(
                "failed to reserve decision ID in {}: {error}",
                path.display()
            )
        })?;
    let contents = format!("next_id = {next_id}\n");
    file.write_all(contents.as_bytes()).map_err(|error| {
        format!(
            "partial result: failed while advancing {}; ID allocation is uncertain and the counter may be corrupt: {error}",
            path.display()
        )
    })?;
    file.sync_all().map_err(|error| {
        format!(
            "partial result: failed to sync {}; the counter may have advanced and the ID must not be reused: {error}",
            path.display()
        )
    })
}

fn add(root: &Path, args: &[String]) -> Result<(), String> {
    let options = parse_add_options(args)?;
    let title = required_option(&options, "title")?;
    let rationale = required_option(&options, "rationale")?;
    let rejected = required_option(&options, "rejected")?;
    let status = required_option(&options, "status")?;
    let superseded_by = options
        .get("superseded-by")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if !STATUSES.contains(&status.as_str()) {
        return Err(format!(
            "invalid --status {status:?}; expected {}",
            STATUSES.join(", ")
        ));
    }
    validate_field(&title, "title", true)?;
    validate_field(&rationale, "rationale", true)?;
    validate_field(&rejected, "rejected alternative", true)?;
    validate_field(&superseded_by, "superseded by", false)?;
    if status == "superseded" && superseded_by.is_empty() {
        return Err("--superseded-by <D-NNN> is required when --status superseded".to_string());
    }
    if status != "superseded" && !superseded_by.is_empty() {
        return Err("--superseded-by is only valid when --status superseded".to_string());
    }

    let _lock = acquire_lock(root)?;
    require_directory(&root.join("docs"))?;
    let journal_path = exact_path(root, JOURNAL_PATH);
    require_regular_file_or_missing(&journal_path)?;
    let counter_path = exact_path(root, COUNTER_PATH);
    let (counter_bytes, next_id) = read_counter(root).map_err(|error| {
        format!("{error}; decision add never reconstructs a missing or corrupt counter")
    })?;
    let external = collect_external_ids(root)?;

    let (journal_bytes, records, existing_table) = match fs::read(&journal_path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| format!("{} is not valid UTF-8", journal_path.display()))?;
            let (table, records) = parse_journal(&text)
                .map_err(|error| format!("{}: {error}", journal_path.display()))?;
            (Some(bytes), records, Some(table))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (None, Vec::new(), None),
        Err(error) => {
            return Err(format!(
                "failed to read {}: {error}",
                journal_path.display()
            ))
        }
    };
    let mut used_ids: BTreeSet<String> = records.iter().map(|record| record.id.clone()).collect();
    for id in external.ids.keys() {
        if !used_ids.insert(id.clone()) {
            return Err(format!(
                "decision ID {id} is duplicated in an archive or ADR source"
            ));
        }
    }
    validate_cross_references(&records, &external.records, &external.ids)?;
    validate_counter_against_ids(next_id, &records, &external.ids)?;
    let next_counter = next_id
        .checked_add(1)
        .ok_or_else(|| "decision ID counter is exhausted".to_string())?;
    let id = format_id(next_id);
    if used_ids.contains(&id) {
        return Err(format!(
            "counter would reuse existing decision ID {id}; correct {COUNTER_PATH} manually"
        ));
    }
    if !superseded_by.is_empty() {
        parse_id(&superseded_by)?;
        if !used_ids.contains(&superseded_by) {
            return Err(format!("unresolved --superseded-by target {superseded_by}"));
        }
    }

    let row = build_row(&[
        id.clone(),
        utc_date(),
        status,
        title,
        rationale,
        rejected,
        superseded_by,
    ]);

    let mut journal_output = Vec::new();
    if let (Some(existing), Some(table)) = (&journal_bytes, &existing_table) {
        journal_output.extend_from_slice(&existing[..table.end]);
        let needs_newline = !journal_output.ends_with(b"\n");
        if needs_newline {
            journal_output.push(b'\n');
        }
        journal_output.extend_from_slice(row.as_bytes());
        journal_output.extend_from_slice(&existing[table.end..]);
    } else {
        journal_output.extend_from_slice(b"# Decision Journal\n\n");
        journal_output
            .extend_from_slice(format!("| {} |\n", JOURNAL_HEADER.join(" | ")).as_bytes());
        journal_output.extend_from_slice(JOURNAL_SEPARATOR.as_bytes());
        journal_output.push(b'\n');
        journal_output.extend_from_slice(row.as_bytes());
    }

    if let Some(expected) = &journal_bytes {
        let actual = read_bytes(&journal_path)?;
        if &actual != expected {
            return Err(format!(
                "{} changed during the decision operation; no counter or journal write was attempted",
                journal_path.display()
            ));
        }
    } else if fs::symlink_metadata(&journal_path).is_ok() {
        return Err(format!(
            "{} appeared during the decision operation; no write was attempted",
            journal_path.display()
        ));
    }

    write_counter_reserved(&counter_path, &counter_bytes, next_counter).map_err(|error| {
        format!("{error}; do not reuse {id}; inspect the counter before recovery")
    })?;

    let write_result = if let Some(expected) = &journal_bytes {
        let current = fs::read(&journal_path).map_err(|error| {
            format!(
                "partial result: {COUNTER_PATH} advanced to {}; failed to re-read {}: {error}; ID {id} is consumed",
                next_counter,
                journal_path.display()
            )
        })?;
        if &current != expected {
            return Err(format!(
                "partial result: {COUNTER_PATH} advanced to {}; {} changed before append; ID {id} is consumed and the journal was not modified",
                next_counter,
                journal_path.display()
            ));
        }
        let temp_path = journal_path.with_file_name(format!(
            ".decisions-add-{}-{}.tmp",
            std::process::id(),
            LOCK_NONCE.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| {
            let permissions = fs::metadata(&journal_path)?.permissions();
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)?;
            file.set_permissions(permissions)?;
            file.write_all(&journal_output)?;
            file.sync_all()?;
            drop(file);
            if fs::read(&journal_path)? != *expected {
                return Err(std::io::Error::other(
                    "journal changed before replacement; pending output was retained",
                ));
            }
            fs::rename(&temp_path, &journal_path)
        })();
        result.map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!("{error}; inspect pending output at {}", temp_path.display()),
            )
        })
    } else {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&journal_path)
            .map_err(|error| {
                format!(
                    "partial result: {COUNTER_PATH} advanced to {}; could not create {}: {error}; ID {id} is consumed",
                    next_counter,
                    journal_path.display()
                )
            })?;
        file.write_all(&journal_output)
            .and_then(|_| file.sync_all())
    };
    write_result.map_err(|error| {
        format!(
            "partial result: {COUNTER_PATH} advanced to {}; writing {} failed: {error}; ID {id} is consumed. Inspect the journal and counter before recovery",
            next_id + 1,
            journal_path.display()
        )
    })?;
    println!("Added {id} to {JOURNAL_PATH}");
    Ok(())
}

fn encode_legacy(text: &str, table: &ParsedTable, plan: &MigrationPlan) -> String {
    let mut replacement = String::new();
    replacement.push_str(&format!("| {} |\n", JOURNAL_HEADER.join(" | ")));
    replacement.push_str(JOURNAL_SEPARATOR);
    replacement.push('\n');
    for record in &plan.records {
        replacement.push_str(&build_row(&[
            record.id.clone(),
            record.date.clone(),
            record.status.clone(),
            record.title.clone(),
            record.rationale.clone(),
            record.rejected_alternative.clone(),
            record.superseded_by.clone(),
        ]));
    }
    format!(
        "{}{}{}",
        &text[..table.start],
        replacement,
        &text[table.end..]
    )
}

fn ensure_legacy_source(root: &Path) -> Result<(Vec<u8>, String, ParsedTable, bool), String> {
    require_directory(&root.join("docs"))?;
    let path = exact_path(root, JOURNAL_PATH);
    let (bytes, text) = read_utf8(&path)?;
    if try_find_modern_table(&text)?.is_some() {
        return Err(format!(
            "{} already contains a modern journal; migration will not overwrite it",
            path.display()
        ));
    }
    let (table, ukrainian) =
        find_legacy_table(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((bytes, text, table, ukrainian))
}

fn migration_plan(root: &Path, output_path: &str) -> Result<(), String> {
    let plan_path = safe_local_path(root, output_path)?;
    let _lock = acquire_lock(root)?;
    let (_, source_text, table, ukrainian) = ensure_legacy_source(root)?;
    if read_existing_counter(root)?.is_some() {
        return Err(format!(
            "{COUNTER_PATH} already exists; migration never overwrites an existing counter"
        ));
    }
    let external = collect_external_ids(root)?;
    validate_cross_references(&[], &external.records, &external.ids)?;
    let highest_id = external
        .ids
        .keys()
        .map(|id| parse_id(id))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max()
        .unwrap_or(0);
    let start_id = highest_id
        .checked_add(1)
        .ok_or_else(|| "decision ID counter is exhausted".to_string())?;
    let records = table
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let id = start_id
                .checked_add(index as u64)
                .ok_or_else(|| "decision ID counter is exhausted".to_string())?;
            Ok(MigrationRecord {
                source_row: row.line,
                id: format_id(id),
                date: row.cells[0].clone(),
                title: row.cells[1].clone(),
                rationale: row.cells[2].clone(),
                rejected_alternative: row.cells[3].clone(),
                superseded_by: String::new(),
                status: "unknown".to_string(),
                reviewed: false,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let source_bytes = source_text.as_bytes();
    let plan = MigrationPlan {
        version: 1,
        source_path: JOURNAL_PATH.to_string(),
        source_identity: if ukrainian {
            "docs/decisions.md:legacy-ukrainian-four-column-table".to_string()
        } else {
            "docs/decisions.md:legacy-english-four-column-table".to_string()
        },
        source_sha256: sha256(source_bytes),
        archive_snapshot_sha256: external.snapshot_sha256,
        records,
        apply_log: None,
    };
    let (_, fresh_text, _, _) = ensure_legacy_source(root)?;
    if sha256(fresh_text.as_bytes()) != plan.source_sha256 {
        return Err(format!(
            "{} changed while the migration plan was being prepared",
            JOURNAL_PATH
        ));
    }
    let serialized = toml::to_string(&plan)
        .map_err(|error| format!("failed to serialize migration plan: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&plan_path)
        .map_err(|error| {
            format!(
                "failed to create migration plan {} without overwriting it: {error}",
                plan_path.display()
            )
        })?;
    file.write_all(serialized.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| {
            format!(
                "partial result: failed to write migration plan {}; inspect or remove the partial plan manually: {error}",
                plan_path.display()
            )
        })?;
    println!("Created reviewable migration plan: {}", plan_path.display());
    println!("Source: {JOURNAL_PATH} ({})", plan.source_sha256);
    println!(
        "Detected {} legacy rows; source header: {}",
        plan.records.len(),
        if ukrainian { "Ukrainian" } else { "English" }
    );
    Ok(())
}

fn load_plan(path: &Path) -> Result<(Vec<u8>, MigrationPlan), String> {
    require_regular_file_or_missing(path)?;
    let bytes = read_bytes(path)?;
    let text = String::from_utf8(bytes.clone())
        .map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    let plan: MigrationPlan = toml::from_str(&text)
        .map_err(|error| format!("invalid migration plan {}: {error}", path.display()))?;
    if plan.version != 1 {
        return Err(format!(
            "unsupported migration plan version {}; expected 1",
            plan.version
        ));
    }
    Ok((bytes, plan))
}

fn validate_plan(plan: &MigrationPlan, external: &ExternalIndex) -> Result<(), String> {
    if plan.source_path != JOURNAL_PATH
        || ![
            "docs/decisions.md:legacy-english-four-column-table",
            "docs/decisions.md:legacy-ukrainian-four-column-table",
        ]
        .contains(&plan.source_identity.as_str())
    {
        return Err(format!(
            "migration plan source identity must refer to {JOURNAL_PATH}"
        ));
    }
    let mut ids = BTreeSet::new();
    for record in &plan.records {
        parse_id(&record.id)?;
        if !ids.insert(record.id.clone()) {
            return Err(format!(
                "migration plan contains duplicate ID {}",
                record.id
            ));
        }
        if external.ids.contains_key(&record.id) {
            return Err(format!(
                "migration plan ID {} collides with archived decision source {}",
                record.id, external.ids[&record.id]
            ));
        }
        if !valid_date(&record.date) {
            return Err(format!(
                "migration plan row {} has invalid date {:?}",
                record.source_row, record.date
            ));
        }
        for (value, label) in [
            (&record.title, "title"),
            (&record.rationale, "rationale"),
            (&record.rejected_alternative, "rejected alternative"),
            (&record.superseded_by, "superseded by"),
        ] {
            validate_field(value, label, false)
                .map_err(|error| format!("migration plan row {}: {error}", record.source_row))?;
        }
        if !STATUSES.contains(&record.status.as_str()) {
            return Err(format!(
                "migration plan row {} has invalid status {:?}; expected {}",
                record.source_row,
                record.status,
                STATUSES.join(", ")
            ));
        }
        if record.status != "unknown" && !record.reviewed {
            return Err(format!(
                "migration plan row {} has status {:?} but reviewed=false; set reviewed=true after explicit review",
                record.source_row, record.status
            ));
        }
        if record.status == "superseded" && record.superseded_by.is_empty() {
            return Err(format!(
                "migration plan row {} is superseded but has no superseded_by target",
                record.source_row
            ));
        }
        if !record.superseded_by.is_empty() {
            if record.status != "superseded" {
                return Err(format!(
                    "migration plan row {} has superseded_by but is not superseded",
                    record.source_row
                ));
            }
            parse_id(&record.superseded_by).map_err(|error| {
                format!(
                    "migration plan row {} has invalid superseded_by: {error}",
                    record.source_row
                )
            })?;
            if record.superseded_by == record.id {
                return Err(format!(
                    "migration plan row {} cannot supersede itself",
                    record.source_row
                ));
            }
        }
    }
    let mut known: BTreeSet<String> = ids;
    known.extend(external.ids.keys().cloned());
    for record in &plan.records {
        if !record.superseded_by.is_empty() && !known.contains(&record.superseded_by) {
            return Err(format!(
                "migration plan row {} references unresolved decision {}",
                record.source_row, record.superseded_by
            ));
        }
    }
    let plan_records: Vec<JournalRecord> = plan
        .records
        .iter()
        .map(|record| JournalRecord {
            id: record.id.clone(),
            status: record.status.clone(),
            superseded_by: record.superseded_by.clone(),
        })
        .collect();
    validate_cross_references(&plan_records, &external.records, &external.ids)?;
    Ok(())
}

fn preview(root: &Path, plan_argument: &str) -> Result<(), String> {
    let path = safe_local_path(root, plan_argument)?;
    let (bytes, plan) = load_plan(&path)?;
    if plan.apply_log.is_some() {
        return Err("this migration plan already has an apply log; create a new plan".to_string());
    }
    let external = collect_external_ids(root)?;
    validate_plan(&plan, &external)?;
    if external.snapshot_sha256 != plan.archive_snapshot_sha256 {
        return Err("decision archive/ADR sources changed since the plan was created".to_string());
    }
    let source_path = exact_path(root, JOURNAL_PATH);
    let (source_bytes, source_text) = read_utf8(&source_path)?;
    if sha256(&source_bytes) != plan.source_sha256 {
        return Err(format!(
            "{} changed since the plan was created; create a new plan",
            JOURNAL_PATH
        ));
    }
    let (source_table, _) = find_legacy_table(&source_text)?;
    println!(
        "Plan SHA-256 (confirm this exact value on apply): {}",
        sha256(&bytes)
    );
    println!("Source SHA-256: {}", plan.source_sha256);
    println!("Status values other than `unknown` require reviewed = true.");
    print!("{}", encode_legacy(&source_text, &source_table, &plan));
    Ok(())
}

fn append_apply_log(path: &Path, expected_hash: &str, log: ApplyLog) -> Result<(), String> {
    let current = read_bytes(path)?;
    if sha256(&current) != expected_hash {
        return Err(format!(
            "migration plan {} changed during apply; its review log was not appended",
            path.display()
        ));
    }
    let serialized = toml::to_string(&ApplyLogEnvelope { apply_log: log })
        .map_err(|error| format!("failed to serialize apply log: {error}"))?;
    let mut file = OpenOptions::new()
        .append(true)
        .open(path)
        .map_err(|error| format!("failed to append review log to {}: {error}", path.display()))?;
    file.write_all(b"\n")
        .and_then(|_| file.write_all(serialized.as_bytes()))
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("failed to append review log to {}: {error}", path.display()))
}

fn record_logs(plan: &MigrationPlan, outcome: &str, error: &str) -> Vec<ApplyRecordLog> {
    plan.records
        .iter()
        .map(|record| ApplyRecordLog {
            source_row: record.source_row,
            id: record.id.clone(),
            outcome: outcome.to_string(),
            error: error.to_string(),
        })
        .collect()
}

fn make_backup_path(source: &Path, source_hash: &str) -> PathBuf {
    let file_name = source
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("decisions.md");
    source.with_file_name(format!("{file_name}.migration-backup-{source_hash}.md"))
}

fn migration_temp_path(source: &Path, source_hash: &str) -> PathBuf {
    source.with_file_name(format!(
        ".decisions-migration-{}-{}.tmp",
        &source_hash[..12],
        std::process::id()
    ))
}

fn require_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(format!(
            "target {} already exists; refusing to overwrite it",
            path.display()
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "failed to inspect target {}: {error}",
            path.display()
        )),
    }
}

fn init(root: &Path) -> Result<(), String> {
    let _lock = acquire_lock(root)?;
    let docs = root.join("docs");
    match fs::create_dir(&docs) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(format!("failed to create {}: {error}", docs.display())),
    }
    require_directory(&docs)?;
    let journal = exact_path(root, JOURNAL_PATH);
    let counter = exact_path(root, COUNTER_PATH);
    require_absent(&journal)?;
    require_absent(&counter)?;
    if !collect_external_ids(root)?.ids.is_empty() {
        return Err(
            "cannot initialize a new sequence while archived decision IDs exist; recover the original sequence instead"
                .to_string(),
        );
    }
    let mut counter_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&counter)
        .map_err(|error| format!("failed to create {}: {error}", counter.display()))?;
    counter_file
        .write_all(b"next_id = 1\n")
        .and_then(|_| counter_file.sync_all())
        .map_err(|error| {
            format!(
                "partial result: {} may be incomplete; inspect it before recovery: {error}",
                counter.display()
            )
        })?;
    let mut journal_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&journal)
        .map_err(|error| {
            format!(
                "partial result: {} was created but {} could not be created; inspect both before recovery: {error}",
                counter.display(),
                journal.display()
            )
        })?;
    let content = format!(
        "# Decision Journal\n\n| {} |\n{}\n",
        JOURNAL_HEADER.join(" | "),
        JOURNAL_SEPARATOR
    );
    journal_file
        .write_all(content.as_bytes())
        .and_then(|_| journal_file.sync_all())
        .map_err(|error| {
            format!(
                "partial result: {} may be incomplete and {} was created; inspect both before recovery: {error}",
                journal.display(),
                counter.display()
            )
        })?;
    println!("Initialized {JOURNAL_PATH} and {COUNTER_PATH}.");
    Ok(())
}

fn replace_source_safely(
    source_path: &Path,
    backup_path: &Path,
    source_bytes: &[u8],
    output_bytes: &[u8],
    expected_hash: &str,
    reserve_counter: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut backup = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(backup_path)
        .map_err(|error| {
            format!(
                "failed to create recovery backup {} without overwriting it: {error}",
                backup_path.display()
            )
        })?;
    if let Err(error) = backup
        .write_all(source_bytes)
        .and_then(|_| backup.sync_all())
    {
        return Err(format!(
            "partial result: recovery backup {} may be incomplete; source {} remains unchanged: {error}",
            backup_path.display(),
            source_path.display()
        ));
    }

    let temp_path = migration_temp_path(source_path, expected_hash);
    let mut temp = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|error| {
            format!(
                "partial result: backup is preserved at {}; could not create {}: {error}",
                backup_path.display(),
                temp_path.display()
            )
        })?;
    if let Err(error) = temp.write_all(output_bytes).and_then(|_| temp.sync_all()) {
        return Err(format!(
            "partial result: backup is preserved at {}; temporary output {} may be incomplete: {error}",
            backup_path.display(),
            temp_path.display()
        ));
    }
    drop(temp);

    let latest = read_bytes(source_path).map_err(|error| {
        format!(
            "failed to re-read source {}; original is unchanged, and recovery backup is at {}: {error}",
            source_path.display(),
            backup_path.display()
        )
    })?;
    if sha256(&latest) != expected_hash {
        let _ = fs::remove_file(&temp_path);
        return Err(format!(
            "source {} changed before counter reservation; original was not overwritten and backup is at {}",
            source_path.display(),
            backup_path.display()
        ));
    }
    if latest != source_bytes {
        let _ = fs::remove_file(&temp_path);
        return Err(format!(
            "source {} bytes changed before counter reservation; original was not overwritten and backup is at {}",
            source_path.display(),
            backup_path.display()
        ));
    }
    reserve_counter()?;

    let latest = read_bytes(source_path).map_err(|error| {
        format!(
            "partial result: counter was created; failed to re-read source {}. Recovery backup: {}: {error}",
            source_path.display(),
            backup_path.display()
        )
    })?;
    if sha256(&latest) != expected_hash || latest != source_bytes {
        let _ = fs::remove_file(&temp_path);
        return Err(format!(
            "partial result: counter was created; source {} changed while reserving it; original was not overwritten, backup is at {}; do not reuse allocated IDs",
            source_path.display(),
            backup_path.display()
        ));
    }

    fs::rename(&temp_path, source_path).map_err(|error| {
        format!(
            "partial result: counter was created; failed to replace source {}. Recovery backup is at {}; complete pending output is at {}; inspect before recovery and do not reuse allocated IDs: {error}",
            source_path.display(),
            backup_path.display(),
            temp_path.display()
        )
    })?;
    Ok(())
}

fn migrate_apply(root: &Path, plan_argument: &str, confirmation: &str) -> Result<(), String> {
    if confirmation.len() != 64
        || !confirmation
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(
            "--confirm must be the exact 64-character lowercase SHA-256 printed by preview"
                .to_string(),
        );
    }
    let plan_path = safe_local_path(root, plan_argument)?;
    let _lock = acquire_lock(root)?;
    let (plan_bytes, plan) = load_plan(&plan_path)?;
    let plan_hash = sha256(&plan_bytes);
    if plan_hash != confirmation {
        return Err(format!(
            "confirmation hash mismatch; current plan hash is {plan_hash}; run preview again"
        ));
    }
    if plan.apply_log.is_some() {
        return Err("this migration plan already has an apply log; create a new plan".to_string());
    }

    let preflight = (|| {
        let external = collect_external_ids(root)?;
        validate_plan(&plan, &external)?;
        if external.snapshot_sha256 != plan.archive_snapshot_sha256 {
            return Err(
                "decision archive/ADR sources changed since the plan was created".to_string(),
            );
        }
        let counter_path = exact_path(root, COUNTER_PATH);
        match fs::symlink_metadata(&counter_path) {
            Ok(_) => {
                return Err(format!(
                    "{COUNTER_PATH} already exists; migration never overwrites an existing counter"
                ))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("failed to inspect target {COUNTER_PATH}: {error}")),
        }
        let (source_bytes, source_text) = read_utf8(&exact_path(root, JOURNAL_PATH))?;
        if sha256(&source_bytes) != plan.source_sha256 {
            return Err(format!(
                "{} changed since the plan was created; create a new plan",
                JOURNAL_PATH
            ));
        }
        let (table, _) = find_legacy_table(&source_text)?;
        let backup_path = make_backup_path(&exact_path(root, JOURNAL_PATH), &plan.source_sha256);
        require_absent(&backup_path)?;
        require_absent(&migration_temp_path(
            &exact_path(root, JOURNAL_PATH),
            &plan.source_sha256,
        ))?;
        let source_records = &table.rows;
        if source_records.len() != plan.records.len()
            || source_records
                .iter()
                .zip(&plan.records)
                .any(|(source, mapped)| source.line != mapped.source_row)
        {
            return Err(
                "migration plan row mappings do not match the current source rows".to_string(),
            );
        }
        let mut ids = BTreeSet::new();
        for record in &plan.records {
            if !ids.insert(record.id.clone()) {
                return Err(format!("duplicate migration ID {}", record.id));
            }
        }
        let max_external = external
            .ids
            .keys()
            .map(|id| parse_id(id))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .max()
            .unwrap_or(0);
        if plan
            .records
            .iter()
            .any(|record| parse_id(&record.id).unwrap_or(0) <= max_external)
        {
            return Err(
                "migration plan allocates an ID that is not greater than archived IDs".to_string(),
            );
        }
        let max_id = plan
            .records
            .iter()
            .map(|record| parse_id(&record.id))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .max()
            .unwrap_or(max_external);
        let output = encode_legacy(&source_text, &table, &plan).into_bytes();
        let next_id = max_id
            .checked_add(1)
            .ok_or_else(|| "decision ID counter is exhausted".to_string())?;
        Ok((source_bytes, output, next_id))
    })();

    let (source_bytes, output_bytes, next_id) = match preflight {
        Ok(value) => value,
        Err(error) => {
            let log = ApplyLog {
                outcome: "rejected".to_string(),
                error: error.clone(),
                records: record_logs(&plan, "not-applied", &error),
            };
            let log_result = append_apply_log(&plan_path, &plan_hash, log);
            return match log_result {
                Ok(()) => Err(format!(
                    "{error}; per-record rejection was logged in {}",
                    plan_path.display()
                )),
                Err(log_error) => Err(format!(
                    "{error}; additionally, failed to record rejection in plan: {log_error}"
                )),
            };
        }
    };

    let source_path = exact_path(root, JOURNAL_PATH);
    let backup_path = make_backup_path(&source_path, &plan.source_sha256);
    let apply_result = replace_source_safely(
        &source_path,
        &backup_path,
        &source_bytes,
        &output_bytes,
        &plan.source_sha256,
        || {
            if let Some(parent) = exact_path(root, COUNTER_PATH).parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!(
                        "failed to create counter directory {}: {error}",
                        parent.display()
                    )
                })?;
            }
            let mut counter = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(exact_path(root, COUNTER_PATH))
                .map_err(|error| {
                    format!(
                        "failed to create {} without overwriting it: {error}",
                        COUNTER_PATH
                    )
                })?;
            counter
            .write_all(format!("next_id = {next_id}\n").as_bytes())
            .and_then(|_| counter.sync_all())
            .map_err(|error| {
                format!(
                    "partial result: {} may be corrupt; source still needs migration; inspect and repair the counter manually: {error}",
                    COUNTER_PATH
                )
            })?;
            Ok(())
        },
    );

    let (outcome, error, per_record_outcome) = match apply_result {
        Ok(()) => ("applied", String::new(), "migrated"),
        Err(error) => ("failed", error, "not-migrated"),
    };
    let log = ApplyLog {
        outcome: outcome.to_string(),
        error: error.clone(),
        records: record_logs(&plan, per_record_outcome, &error),
    };
    let log_result = append_apply_log(&plan_path, &plan_hash, log);
    if let Err(log_error) = log_result {
        return Err(format!(
            "{}; per-record outcome logging also failed: {log_error}",
            if error.is_empty() {
                format!(
                    "migration was applied; recovery backup: {}",
                    backup_path.display()
                )
            } else {
                error
            }
        ));
    }
    if !error.is_empty() {
        return Err(format!(
            "{error}; per-record outcomes were logged in {}",
            plan_path.display()
        ));
    }
    println!(
        "Migrated {} decisions. Recovery copy: {}",
        plan.records.len(),
        backup_path.display()
    );
    println!("Counter created: {COUNTER_PATH} (next_id = {next_id})");
    Ok(())
}

fn migrate(root: &Path, args: &[String]) -> Result<(), String> {
    let Some(operation) = args.first().map(String::as_str) else {
        return Err(
            "usage: decision migrate <plan|preview|apply> <local-plan-file> [--confirm <sha256>]"
                .to_string(),
        );
    };
    match operation {
        "plan" if args.len() == 2 => migration_plan(root, &args[1]),
        "preview" if args.len() == 2 => preview(root, &args[1]),
        "apply" if args.len() == 4 && args[2] == "--confirm" => {
            migrate_apply(root, &args[1], &args[3])
        }
        _ => Err(
            "usage: decision migrate plan <local-plan-file> | preview <local-plan-file> | apply <local-plan-file> --confirm <sha256>"
                .to_string(),
        ),
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let Some(operation) = args.first().map(String::as_str) else {
        return Err(
            "usage: decision <init|validate|add|migrate>; add requires --title, --rationale, --rejected, and --status"
                .to_string(),
        );
    };
    match operation {
        "init" if args.len() == 2 && args[1] == "--confirm-no-previous-ids" => init(root),
        "init" => Err(
            "usage: decision init --confirm-no-previous-ids; use only if no decision IDs were ever allocated"
                .to_string(),
        ),
        "validate" if args.len() == 1 => {
            validate(root)?;
            println!("Decision journal is valid.");
            Ok(())
        }
        "add" => add(root, &args[1..]),
        "migrate" => migrate(root, &args[1..]),
        "-h" | "--help" => {
            println!("USAGE: agent-ctl decision init --confirm-no-previous-ids");
            println!("USAGE: agent-ctl decision validate");
            println!("       agent-ctl decision add --title <TEXT> --rationale <TEXT> --rejected <TEXT> --status <STATUS> [--superseded-by <D-NNN>]");
            println!("       agent-ctl decision migrate plan <local-plan-file>");
            println!("       agent-ctl decision migrate preview <local-plan-file>");
            println!(
                "       agent-ctl decision migrate apply <local-plan-file> --confirm <sha256>"
            );
            Ok(())
        }
        other => Err(format!("unknown decision operation {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_NONCE: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            let nonce = TEST_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "agent-ctl-decisions-{}-{nonce}",
                std::process::id()
            ));
            fs::create_dir_all(path.join(".github")).unwrap();
            fs::create_dir_all(path.join("docs")).unwrap();
            Self(path)
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, text).unwrap();
        }

        fn read(&self, path: &str) -> String {
            fs::read_to_string(self.0.join(path)).unwrap()
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn legacy_journal() -> &'static str {
        "# Старий журнал\n\nIntro stays exactly.\n\n| Дата | Рішення | Чому обрано | Що відхилили |\n| --- | --- | --- | --- |\n| 2026-01-02 | Keep `x|y` | Зберігає \\| обґрунтування | Старий шлях |\n\nFooter stays.\n"
    }

    #[test]
    fn migration_preserves_cells_and_non_table_content_and_supports_review() {
        let root = TestRoot::new();
        root.write(JOURNAL_PATH, legacy_journal());
        let plan_path = "migration.toml";
        migration_plan(&root.0, plan_path).unwrap();

        let plan_file = root.0.join(plan_path);
        let (bytes, mut plan) = load_plan(&plan_file).unwrap();
        assert_eq!(plan.records[0].status, "unknown");
        assert!(!plan.records[0].reviewed);
        plan.records[0].status = "accepted".to_string();
        plan.records[0].reviewed = true;
        plan.records[0].title = "Reviewed `x|y`".to_string();
        fs::write(&plan_file, toml::to_string(&plan).unwrap()).unwrap();

        let (edited_bytes, _) = load_plan(&plan_file).unwrap();
        let confirmation = sha256(&edited_bytes);
        assert_ne!(sha256(&bytes), confirmation);
        preview(&root.0, plan_path).unwrap();
        migrate_apply(&root.0, plan_path, &confirmation).unwrap();

        let migrated = root.read(JOURNAL_PATH);
        assert!(migrated.starts_with("# Старий журнал\n\nIntro stays exactly.\n\n"));
        assert!(migrated.contains("| D-001 | 2026-01-02 | accepted | Reviewed `x\\|y` |"));
        assert!(migrated.contains("Зберігає \\| обґрунтування"));
        assert!(migrated.ends_with("\n\nFooter stays.\n"));
        assert!(root.read(COUNTER_PATH).contains("next_id = 2"));
        assert!(root.read(plan_path).contains("outcome = \"migrated\""));
        let backup = fs::read_dir(root.0.join("docs"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains(".migration-backup-"))
            })
            .unwrap();
        assert_eq!(fs::read(backup).unwrap(), legacy_journal().as_bytes());
        add(
            &root.0,
            &args(&[
                "--title",
                "Next",
                "--rationale",
                "Why",
                "--rejected",
                "Else",
                "--status",
                "proposed",
            ]),
        )
        .unwrap();
        let updated = root.read(JOURNAL_PATH);
        assert!(updated.contains("| D-002 |"));
        assert!(updated.ends_with("\n\nFooter stays.\n"));
        validate(&root.0).unwrap();
    }

    #[test]
    fn stale_source_is_rejected_without_changing_journal_or_counter() {
        let root = TestRoot::new();
        root.write(JOURNAL_PATH, legacy_journal());
        migration_plan(&root.0, "migration.toml").unwrap();
        root.write(JOURNAL_PATH, "# user edit\n");
        let before = root.read(JOURNAL_PATH);
        let (_, plan) = load_plan(&root.0.join("migration.toml")).unwrap();
        let plan_hash = sha256(&fs::read(root.0.join("migration.toml")).unwrap());
        let error = migrate_apply(&root.0, "migration.toml", &plan_hash).unwrap_err();
        assert!(error.contains("changed since the plan was created"));
        assert_eq!(root.read(JOURNAL_PATH), before);
        assert!(!root.0.join(COUNTER_PATH).exists());
        assert!(root
            .read("migration.toml")
            .contains("outcome = \"rejected\""));
        assert_eq!(plan.records.len(), 1);
    }

    #[test]
    fn add_requires_counter_and_does_not_reuse_deleted_id() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-004 | 2026-01-02 | accepted | Existing | Why | Else |  |\n",
        );
        root.write(COUNTER_PATH, "next_id = 5\n");
        let add_args = args(&[
            "--title",
            "Новий | вибір",
            "--rationale",
            "Because",
            "--rejected",
            "Other",
            "--status",
            "proposed",
        ]);
        add(&root.0, &add_args).unwrap();
        let after_add = root.read(JOURNAL_PATH);
        assert!(after_add.contains("| D-005 |"));
        assert!(after_add.contains("Новий \\| вибір"));
        assert!(root.read(COUNTER_PATH).contains("next_id = 6"));

        let added_line = after_add
            .lines()
            .find(|line| line.contains("| D-005 |"))
            .unwrap();
        let without_id = after_add.replace(&format!("{added_line}\n"), "");
        root.write(JOURNAL_PATH, &without_id);
        add(&root.0, &add_args).unwrap();
        assert!(root.read(JOURNAL_PATH).contains("| D-006 |"));
        assert!(!root.read(JOURNAL_PATH).contains("| D-005 |"));
        assert!(root.read(COUNTER_PATH).contains("next_id = 7"));
    }

    #[test]
    fn add_accepts_a_fresh_empty_journal_table() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Decision Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n",
        );
        root.write(COUNTER_PATH, "next_id = 1\n");
        add(
            &root.0,
            &args(&[
                "--title",
                "First choice",
                "--rationale",
                "Keeps the journal usable",
                "--rejected",
                "Manual ID allocation",
                "--status",
                "proposed",
            ]),
        )
        .unwrap();
        assert!(root.read(JOURNAL_PATH).contains("| D-001 |"));
        assert!(root.read(COUNTER_PATH).contains("next_id = 2"));
        validate(&root.0).unwrap();
    }

    #[test]
    fn add_fails_closed_when_counter_is_missing_or_corrupt() {
        let root = TestRoot::new();
        let add_args = args(&[
            "--title",
            "Title",
            "--rationale",
            "Rationale",
            "--rejected",
            "Alternative",
            "--status",
            "proposed",
        ]);
        let missing = add(&root.0, &add_args).unwrap_err();
        assert!(missing.contains("never reconstructs a missing or corrupt counter"));
        assert!(!root.0.join(JOURNAL_PATH).exists());

        root.write(COUNTER_PATH, "next_id = maybe\n");
        let corrupt = add(&root.0, &add_args).unwrap_err();
        assert!(corrupt.contains("is corrupt"));
        assert!(!root.0.join(JOURNAL_PATH).exists());
    }

    #[test]
    fn validate_rejects_duplicate_ids_and_stale_counter() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | accepted | One | Why | Else |  |\n| D-001 | 2026-01-03 | rejected | Two | Why | Else |  |\n",
        );
        root.write(COUNTER_PATH, "next_id = 2\n");
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("duplicate decision ID"));

        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-002 | 2026-01-02 | accepted | One | Why | Else |  |\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("not greater than the highest recorded ID"));
    }

    #[test]
    fn archived_task_cards_are_ignored_but_decision_archives_are_checked() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | accepted | One | Why | Else |  |\n",
        );
        root.write(COUNTER_PATH, "next_id = 2\n");
        root.write(
            "docs/archive/tasks/old-task.md",
            "# Archived task\n\nThis task mentions D-001 but is not a decision journal.\n",
        );
        root.write("docs/archive/roadmap-2025.md", "# Archived roadmap\n");
        validate(&root.0).unwrap();

        root.write(
            "docs/archive/decisions.md",
            "# Archived decisions\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-01 | accepted | Archived | Why | Else |  |\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("duplicated in an archive or ADR source"));
    }

    #[test]
    fn adr_directory_aliases_are_enumerated_once() {
        let root = TestRoot::new();
        root.write(
            "docs/adr/D-010.md",
            "---\nid: D-010\ndate: 2026-01-03\nstatus: accepted\nsuperseded_by: null\n---\n# ADR body\n",
        );
        let sources = archive_sources(&root.0).unwrap();
        let adr_file_count = sources
            .iter()
            .filter(|(path, _)| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name == "D-010.md")
            })
            .count();
        assert_eq!(adr_file_count, 1);
        assert_eq!(collect_external_ids(&root.0).unwrap().ids.len(), 1);
    }

    #[test]
    fn adr_frontmatter_ids_collisions_and_cross_source_references_are_validated() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | accepted | Active | Why | Else |  |\n",
        );
        root.write(
            "docs/archive/decisions.md",
            "# Archived decisions\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-002 | 2025-01-02 | accepted | Archived | Why | Else |  |\n| D-003 | 2025-01-03 | superseded | Older | Why | Else | D-010 |\n",
        );
        root.write(
            "docs/adr/D-010.md",
            "---\nid: D-010\ndate: 2026-01-03\nstatus: superseded\nsuperseded_by: D-001\n---\n# ADR body\n",
        );
        root.write(
            "docs/adr/D-011.md",
            "---\nid: D-011\ndate: 2026-01-04\nstatus: superseded\nsuperseded_by: D-002\n---\n# ADR body\n",
        );
        root.write(COUNTER_PATH, "next_id = 12\n");
        validate(&root.0).unwrap();

        root.write(
            "docs/adr/D-010.md",
            "---\nid: D-001\ndate: 2026-01-03\nstatus: accepted\nsuperseded_by: null\n---\n# ADR body\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("duplicated in an archive or ADR source"));
    }

    #[test]
    fn adr_frontmatter_rejects_malformed_and_unresolved_references() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | accepted | Active | Why | Else |  |\n",
        );
        root.write(
            "docs/adr/D-010.md",
            "---\nid: D-010\ndate: 2026-01-03\nstatus: superseded\nsuperseded_by: D-999\n---\n# ADR body\n",
        );
        root.write(COUNTER_PATH, "next_id = 11\n");
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("unresolved decision D-999"));

        root.write(
            "docs/adr/D-010.md",
            "---\nid: D-010\ndate: 2026-01-03\nstatus: accepted\n---\n# Missing relation field\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("must define exactly id, date, status, and superseded_by"));
    }

    #[test]
    fn validate_checks_superseded_references() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | superseded | Old | Why | Else | D-002 |\n| D-002 | 2026-01-03 | accepted | New | Why | Else |  |\n",
        );
        root.write(COUNTER_PATH, "next_id = 3\n");
        validate(&root.0).unwrap();

        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | superseded | Old | Why | Else | D-003 |\n| D-002 | 2026-01-03 | accepted | New | Why | Else |  |\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("unresolved decision D-003"));
    }

    #[test]
    fn generated_placeholder_is_accepted_but_a_replacement_requires_superseded_status() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | proposed | Example | Why | Else | — |\n",
        );
        root.write(COUNTER_PATH, "next_id = 2\n");
        validate(&root.0).unwrap();
        add(
            &root.0,
            &args(&[
                "--title",
                "Next",
                "--rationale",
                "Why",
                "--rejected",
                "Else",
                "--status",
                "proposed",
            ]),
        )
        .unwrap();
        assert!(root.read(JOURNAL_PATH).contains("| D-002 |"));

        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | accepted | One | Why | Else | D-002 |\n| D-002 | 2026-01-03 | accepted | Two | Why | Else | — |\n",
        );
        assert!(validate(&root.0)
            .unwrap_err()
            .contains("but is not superseded"));
    }

    #[test]
    fn validate_rejects_replacement_cycles() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n| D-001 | 2026-01-02 | superseded | One | Why | Else | D-002 |\n| D-002 | 2026-01-03 | superseded | Two | Why | Else | D-001 |\n",
        );
        root.write(COUNTER_PATH, "next_id = 3\n");
        assert!(validate(&root.0).unwrap_err().contains("replacement cycle"));
    }

    #[test]
    fn migration_rejects_preexisting_counter_and_logs_failure() {
        let root = TestRoot::new();
        root.write(JOURNAL_PATH, legacy_journal());
        migration_plan(&root.0, "migration.toml").unwrap();
        root.write(COUNTER_PATH, "next_id = 1\n");
        let plan_hash = sha256(&fs::read(root.0.join("migration.toml")).unwrap());
        let error = migrate_apply(&root.0, "migration.toml", &plan_hash).unwrap_err();
        assert!(error.contains("never overwrites an existing counter"));
        assert_eq!(root.read(JOURNAL_PATH), legacy_journal());
        assert!(root
            .read("migration.toml")
            .contains("outcome = \"rejected\""));
    }

    #[test]
    fn markdown_table_parser_supports_escaped_pipes_and_inline_code() {
        let cells = parse_table_row("| A \\| B | `x|y` |").unwrap().unwrap();
        assert_eq!(cells, ["A \\| B", "`x|y`"]);
        assert!(parse_table_row("| A | `unfinished |")
            .unwrap_err()
            .contains("unclosed inline-code"));
    }

    #[test]
    fn migration_rejects_ambiguous_decision_tables() {
        let root = TestRoot::new();
        let modern = "| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |\n| --- | --- | --- | --- | --- | --- | --- |\n";
        root.write(
            JOURNAL_PATH,
            &format!("{modern}\n{modern}\n{}", legacy_journal()),
        );
        let error = migration_plan(&root.0, "migration.toml").unwrap_err();
        assert!(error.contains("found 2"));
        assert!(!root.0.join("migration.toml").exists());
    }

    #[test]
    fn migration_supports_an_empty_legacy_table() {
        let root = TestRoot::new();
        root.write(
            JOURNAL_PATH,
            "# Journal\n\n| Date | Decision | Rationale | Rejected Alternative |\n| --- | --- | --- | --- |\n",
        );
        migration_plan(&root.0, "migration.toml").unwrap();
        let plan_bytes = fs::read(root.0.join("migration.toml")).unwrap();
        preview(&root.0, "migration.toml").unwrap();
        migrate_apply(&root.0, "migration.toml", &sha256(&plan_bytes)).unwrap();
        assert_eq!(root.read(COUNTER_PATH), "next_id = 1\n");
        validate(&root.0).unwrap();
    }

    #[test]
    fn init_requires_confirmation_and_preserves_existing_state() {
        let root = TestRoot::new();
        assert!(run(&root.0, &args(&["init"])).is_err());
        assert!(!root.0.join(COUNTER_PATH).exists());
        run(&root.0, &args(&["init", "--confirm-no-previous-ids"])).unwrap();
        validate(&root.0).unwrap();
        let journal = root.read(JOURNAL_PATH);
        assert!(run(&root.0, &args(&["init", "--confirm-no-previous-ids"])).is_err());
        assert_eq!(root.read(JOURNAL_PATH), journal);
        assert_eq!(root.read(COUNTER_PATH), "next_id = 1\n");

        let archived = TestRoot::new();
        archived.write(
            "docs/adr/D-001.md",
            "---\nid: D-001\ndate: 2026-01-03\nstatus: accepted\nsuperseded_by: null\n---\n# ADR\n",
        );
        assert!(run(&archived.0, &args(&["init", "--confirm-no-previous-ids"])).is_err());
        assert!(!archived.0.join(COUNTER_PATH).exists());
    }
}

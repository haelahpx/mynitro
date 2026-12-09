use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Default, Serialize)]
pub struct DockerContainer {
    pub id: String,
    pub full_id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub health: String,
    pub ports: String,
    pub created_at: String,
    pub running_for: String,
    pub size: String,
    pub networks: String,
    pub compose_project: String,
    pub compose_service: String,
    pub compose_working_dir: String,
    pub compose_config_files: String,
    pub cpu_pct: f32,
    pub mem_usage: String,
    pub mem_pct: f32,
    pub net_io: String,
    pub block_io: String,
    pub pids: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ComposeStack {
    pub name: String,
    pub status: String,
    pub config_files: String,
    pub working_dir: String,
    pub running_count: usize,
    pub total_count: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DockerSnapshot {
    pub available: bool,
    pub daemon_running: bool,
    pub version: String,
    pub error: Option<String>,
    pub total_containers: usize,
    pub running_containers: usize,
    pub paused_containers: usize,
    pub stopped_containers: usize,
    pub total_cpu_pct: f32,
    pub total_mem_pct: f32,
    pub containers: Vec<DockerContainer>,
    pub stacks: Vec<ComposeStack>,
}

#[derive(Deserialize)]
struct RawPsRow {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(rename = "Names", default)]
    names: String,
    #[serde(rename = "Image", default)]
    image: String,
    #[serde(rename = "State", default)]
    state: String,
    #[serde(rename = "Status", default)]
    status: String,
    #[serde(rename = "HealthStatus", default)]
    health_status: String,
    #[serde(rename = "Ports", default)]
    ports: String,
    #[serde(rename = "CreatedAt", default)]
    created_at: String,
    #[serde(rename = "RunningFor", default)]
    running_for: String,
    #[serde(rename = "Size", default)]
    size: String,
    #[serde(rename = "Networks", default)]
    networks: String,
    #[serde(rename = "Labels", default)]
    labels: String,
}

#[derive(Deserialize)]
struct RawStatsRow {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(rename = "CPUPerc", default)]
    cpu_perc: String,
    #[serde(rename = "MemUsage", default)]
    mem_usage: String,
    #[serde(rename = "MemPerc", default)]
    mem_perc: String,
    #[serde(rename = "NetIO", default)]
    net_io: String,
    #[serde(rename = "BlockIO", default)]
    block_io: String,
    #[serde(rename = "PIDs", default)]
    pids: String,
}

#[derive(Deserialize)]
struct RawComposeRow {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Status", default)]
    status: String,
    #[serde(rename = "ConfigFiles", default)]
    config_files: String,
}

fn parse_pct(s: &str) -> f32 {
    s.trim()
        .trim_end_matches('%')
        .replace(',', ".")
        .parse::<f32>()
        .unwrap_or(0.0)
}

fn parse_labels(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for entry in raw.split(',') {
        if let Some((k, v)) = entry.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn short_id(id: &str) -> String {
    id.chars().take(12).collect()
}

fn detect_docker_version() -> Option<String> {
    let out = Command::new("docker")
        .args(["version", "--format", "{{.Server.Version}}"])
        .output()
        .ok()?;
    if out.status.success() {
        let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !v.is_empty() {
            return Some(v);
        }
    }
    None
}

fn is_valid_id_or_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn trim_output(stdout: &[u8], stderr: &[u8]) -> String {
    let out = String::from_utf8_lossy(stdout);
    let err = String::from_utf8_lossy(stderr);
    let combined = if out.trim().is_empty() {
        err.trim().to_string()
    } else if err.trim().is_empty() {
        out.trim().to_string()
    } else {
        format!("{}\n{}", out.trim(), err.trim())
    };
    const MAX_CHARS: usize = 6000;
    let count = combined.chars().count();
    if count > MAX_CHARS {
        let tail: String = combined.chars().skip(count - MAX_CHARS).collect();
        format!("…\n{tail}")
    } else {
        combined
    }
}

pub fn collect_docker_snapshot() -> DockerSnapshot {
    let mut snap = DockerSnapshot::default();

    let ps_out = match Command::new("docker")
        .args(["ps", "-a", "--no-trunc", "--format", "{{json .}}"])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            snap.available = false;
            snap.daemon_running = false;
            snap.error = Some(if e.kind() == std::io::ErrorKind::NotFound {
                "Docker CLI is not installed on this system.".to_string()
            } else {
                format!("Failed to invoke docker: {e}")
            });
            return snap;
        }
    };

    snap.available = true;
    if !ps_out.status.success() {
        snap.daemon_running = false;
        let err_msg = String::from_utf8_lossy(&ps_out.stderr).trim().to_string();
        snap.error = Some(if err_msg.is_empty() {
            "Docker daemon is not running or inaccessible.".to_string()
        } else {
            err_msg
        });
        return snap;
    }

    snap.daemon_running = true;
    snap.version = detect_docker_version().unwrap_or_default();

    let mut containers: Vec<DockerContainer> = Vec::new();
    let stdout = String::from_utf8_lossy(&ps_out.stdout);
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(row) = serde_json::from_str::<RawPsRow>(line) else {
            continue;
        };
        let labels = parse_labels(&row.labels);
        let full_id = row.id.clone();
        let id = short_id(&full_id);
        let state = row.state.to_lowercase();
        let health = if row.health_status.is_empty() || row.health_status == "none" {
            String::new()
        } else {
            row.health_status.to_lowercase()
        };

        let compose_project = labels
            .get("com.docker.compose.project")
            .cloned()
            .unwrap_or_default();
        let compose_service = labels
            .get("com.docker.compose.service")
            .cloned()
            .unwrap_or_default();
        let compose_working_dir = labels
            .get("com.docker.compose.project.working_dir")
            .cloned()
            .unwrap_or_default();
        let compose_config_files = labels
            .get("com.docker.compose.project.config_files")
            .cloned()
            .unwrap_or_default();

        match state.as_str() {
            "running" => snap.running_containers += 1,
            "paused" => snap.paused_containers += 1,
            _ => snap.stopped_containers += 1,
        }

        containers.push(DockerContainer {
            id,
            full_id,
            name: row.names.trim_start_matches('/').to_string(),
            image: row.image,
            state,
            status: row.status,
            health,
            ports: row.ports,
            created_at: row.created_at,
            running_for: row.running_for,
            size: row.size,
            networks: row.networks,
            compose_project,
            compose_service,
            compose_working_dir,
            compose_config_files,
            ..Default::default()
        });
    }

    // Fetch live CPU/memory/IO stats only if at least one container is running
    if snap.running_containers > 0 {
        if let Ok(stats_out) = Command::new("docker")
            .args(["stats", "--no-stream", "--format", "{{json .}}"])
            .output()
        {
            if stats_out.status.success() {
                let mut stats_map: HashMap<String, RawStatsRow> = HashMap::new();
                for line in String::from_utf8_lossy(&stats_out.stdout).lines() {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    if let Ok(row) = serde_json::from_str::<RawStatsRow>(line) {
                        stats_map.insert(short_id(&row.id), row);
                    }
                }
                for c in &mut containers {
                    if let Some(st) = stats_map.get(&c.id) {
                        c.cpu_pct = parse_pct(&st.cpu_perc);
                        c.mem_pct = parse_pct(&st.mem_perc);
                        c.mem_usage = st.mem_usage.clone();
                        c.net_io = st.net_io.clone();
                        c.block_io = st.block_io.clone();
                        c.pids = st.pids.trim().parse::<u32>().unwrap_or(0);
                        snap.total_cpu_pct += c.cpu_pct;
                        snap.total_mem_pct += c.mem_pct;
                    }
                }
            }
        }
    }

    // Build Compose stacks map from `docker compose ls -a --format json` and container labels
    let mut stacks_map: HashMap<String, ComposeStack> = HashMap::new();
    if let Ok(comp_out) = Command::new("docker")
        .args(["compose", "ls", "-a", "--format", "json"])
        .output()
    {
        if comp_out.status.success() {
            let txt = String::from_utf8_lossy(&comp_out.stdout);
            if let Ok(rows) = serde_json::from_str::<Vec<RawComposeRow>>(txt.trim()) {
                for r in rows {
                    if r.name.is_empty() {
                        continue;
                    }
                    let working_dir = r
                        .config_files
                        .split(',')
                        .next()
                        .and_then(|p| Path::new(p.trim()).parent())
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    stacks_map.insert(
                        r.name.clone(),
                        ComposeStack {
                            name: r.name,
                            status: r.status,
                            config_files: r.config_files,
                            working_dir,
                            running_count: 0,
                            total_count: 0,
                        },
                    );
                }
            }
        }
    }

    for c in &containers {
        if c.compose_project.is_empty() {
            continue;
        }
        let entry = stacks_map
            .entry(c.compose_project.clone())
            .or_insert_with(|| ComposeStack {
                name: c.compose_project.clone(),
                status: String::new(),
                config_files: c.compose_config_files.clone(),
                working_dir: c.compose_working_dir.clone(),
                running_count: 0,
                total_count: 0,
            });
        if entry.working_dir.is_empty() && !c.compose_working_dir.is_empty() {
            entry.working_dir = c.compose_working_dir.clone();
        }
        if entry.config_files.is_empty() && !c.compose_config_files.is_empty() {
            entry.config_files = c.compose_config_files.clone();
        }
        entry.total_count += 1;
        if c.state == "running" {
            entry.running_count += 1;
        }
    }

    let mut stacks: Vec<ComposeStack> = stacks_map.into_values().collect();
    stacks.sort_by(|a, b| {
        b.running_count
            .cmp(&a.running_count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    // Sort containers: running first, then paused, then stopped; alphabetically inside each group
    containers.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "running" => 0,
            "restarting" => 1,
            "paused" => 2,
            _ => 3,
        };
        rank(&a.state)
            .cmp(&rank(&b.state))
            .then_with(|| a.compose_project.cmp(&b.compose_project))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    snap.total_containers = containers.len();
    snap.containers = containers;
    snap.stacks = stacks;
    snap
}

fn build_compose_command(
    project: &str,
    working_dir: &str,
    config_files: &str,
    require_files: bool,
) -> Result<Command, String> {
    if !is_valid_id_or_name(project) {
        return Err("Invalid compose project name".to_string());
    }
    let mut cmd = Command::new("docker");
    cmd.arg("compose");
    cmd.args(["-p", project]);

    let mut added_file = false;
    for raw_file in config_files.split(',') {
        let f = raw_file.trim();
        if !f.is_empty() && Path::new(f).exists() {
            cmd.args(["-f", f]);
            added_file = true;
        }
    }

    if !working_dir.is_empty() && Path::new(working_dir).is_dir() {
        cmd.current_dir(working_dir);
    } else if require_files && !added_file {
        return Err("Compose working directory or config file not found on disk".to_string());
    }

    Ok(cmd)
}

pub fn container_action(
    id: &str,
    action: &str,
    compose_project: Option<&str>,
    compose_service: Option<&str>,
    compose_working_dir: Option<&str>,
    compose_config_files: Option<&str>,
) -> Result<String, String> {
    if !is_valid_id_or_name(id) {
        return Err("Invalid container ID".to_string());
    }

    if action == "rebuild" {
        let proj = compose_project.unwrap_or("").trim();
        let svc = compose_service.unwrap_or("").trim();
        let wdir = compose_working_dir.unwrap_or("").trim();
        let cfiles = compose_config_files.unwrap_or("").trim();
        if proj.is_empty() || svc.is_empty() {
            return Err("Rebuild is only supported for Docker Compose containers.".to_string());
        }
        if !is_valid_id_or_name(svc) {
            return Err("Invalid compose service name".to_string());
        }
        let mut cmd = build_compose_command(proj, wdir, cfiles, true)?;
        cmd.args(["up", "-d", "--build", "--force-recreate", svc]);
        let out = cmd
            .output()
            .map_err(|e| format!("Failed to run docker compose rebuild: {e}"))?;
        let text = trim_output(&out.stdout, &out.stderr);
        return if out.status.success() {
            Ok(text)
        } else {
            Err(if text.is_empty() {
                "docker compose rebuild failed".to_string()
            } else {
                text
            })
        };
    }

    let args: Vec<&str> = match action {
        "start" => vec!["start", id],
        "stop" => vec!["stop", id],
        "restart" => vec!["restart", id],
        "pause" => vec!["pause", id],
        "unpause" => vec!["unpause", id],
        "remove" => vec!["rm", "-f", id],
        _ => return Err(format!("Unsupported container action: {action}")),
    };

    let out = Command::new("docker")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute docker {action}: {e}"))?;
    let text = trim_output(&out.stdout, &out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            format!("docker {action} failed")
        } else {
            text
        })
    }
}

pub fn compose_action(
    project: &str,
    working_dir: &str,
    config_files: &str,
    action: &str,
) -> Result<String, String> {
    let require_files = matches!(action, "up" | "start" | "rebuild" | "pull");
    let mut cmd = build_compose_command(project, working_dir, config_files, require_files)?;
    match action {
        "up" | "start" => {
            cmd.args(["up", "-d"]);
        }
        "rebuild" => {
            cmd.args(["up", "-d", "--build"]);
        }
        "down" => {
            cmd.arg("down");
        }
        "stop" => {
            cmd.arg("stop");
        }
        "restart" => {
            cmd.arg("restart");
        }
        "pull" => {
            cmd.arg("pull");
        }
        _ => return Err(format!("Unsupported compose action: {action}")),
    }

    let out = cmd
        .output()
        .map_err(|e| format!("Failed to execute docker compose {action}: {e}"))?;
    let text = trim_output(&out.stdout, &out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            format!("docker compose {action} failed")
        } else {
            text
        })
    }
}

pub fn container_logs(id: &str, tail: u32) -> Result<String, String> {
    if !is_valid_id_or_name(id) {
        return Err("Invalid container ID".to_string());
    }
    let tail_str = tail.clamp(20, 1500).to_string();
    let out = Command::new("docker")
        .args(["logs", "--tail", &tail_str, "--timestamps", id])
        .output()
        .map_err(|e| format!("Failed to fetch container logs: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Failed to read container logs".to_string()
        } else {
            err
        });
    }
    Ok(trim_output(&out.stdout, &out.stderr))
}

pub fn prune_stopped_containers() -> Result<String, String> {
    let out = Command::new("docker")
        .args(["container", "prune", "-f"])
        .output()
        .map_err(|e| format!("Failed to prune containers: {e}"))?;
    let text = trim_output(&out.stdout, &out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            "docker container prune failed".to_string()
        } else {
            text
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_percentages_and_labels() {
        assert!((parse_pct("3.50%") - 3.5).abs() < 0.001);
        assert!((parse_pct("0.00%") - 0.0).abs() < 0.001);
        let labels = parse_labels("com.docker.compose.project=demo,com.docker.compose.service=web");
        assert_eq!(labels.get("com.docker.compose.project").map(String::as_str), Some("demo"));
        assert_eq!(labels.get("com.docker.compose.service").map(String::as_str), Some("web"));
    }

    #[test]
    fn validates_ids_and_names() {
        assert!(is_valid_id_or_name("906220b70c78"));
        assert!(is_valid_id_or_name("studioini-pos_db.1"));
        assert!(!is_valid_id_or_name(""));
        assert!(!is_valid_id_or_name("bad;rm -rf /"));
    }

    #[test]
    fn collects_snapshot_without_panic() {
        let snap = collect_docker_snapshot();
        assert_eq!(snap.total_containers, snap.containers.len());
    }
}

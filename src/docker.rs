use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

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
pub struct DockerDiskItem {
    pub item_type: String,
    pub total_count: String,
    pub active: String,
    pub size: String,
    pub reclaimable: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DockerAlert {
    pub seq: u64,
    pub id: String,
    pub name: String,
    pub kind: String, // "crashed" | "unhealthy"
    pub message: String,
    pub ts: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct InspectMount {
    pub mount_type: String,
    pub source: String,
    pub destination: String,
    pub rw: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct InspectNetwork {
    pub name: String,
    pub ip: String,
    pub gateway: String,
    pub mac: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DockerInspectInfo {
    pub id: String,
    pub name: String,
    pub image: String,
    pub created: String,
    pub state: String,
    pub restart_policy: String,
    pub working_dir: String,
    pub cmd: String,
    pub entrypoint: String,
    pub env: Vec<String>,
    pub mounts: Vec<InspectMount>,
    pub networks: Vec<InspectNetwork>,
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
    pub disk_usage: Vec<DockerDiskItem>,
    pub alerts: Vec<DockerAlert>,
}

#[derive(Deserialize)]
struct RawDfRow {
    #[serde(rename = "Type", default)]
    item_type: String,
    #[serde(rename = "TotalCount", default)]
    total_count: String,
    #[serde(rename = "Active", default)]
    active: String,
    #[serde(rename = "Size", default)]
    size: String,
    #[serde(rename = "Reclaimable", default)]
    reclaimable: String,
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

pub fn collect_docker_df() -> Vec<DockerDiskItem> {
    let Ok(out) = Command::new("docker")
        .args(["system", "df", "--format", "{{json .}}"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut items = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(row) = serde_json::from_str::<RawDfRow>(line) {
            items.push(DockerDiskItem {
                item_type: row.item_type,
                total_count: row.total_count,
                active: row.active,
                size: row.size,
                reclaimable: row.reclaimable,
            });
        }
    }
    items
}

pub fn prune_docker(target: &str) -> Result<String, String> {
    let args: Vec<&str> = match target {
        "containers" | "" => vec!["container", "prune", "-f"],
        "images" => vec!["image", "prune", "-f"],
        "cache" => vec!["builder", "prune", "-f"],
        "volumes" => vec!["volume", "prune", "-f"],
        _ => return Err(format!("Unsupported prune target: {target}")),
    };
    let out = Command::new("docker")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to prune docker {target}: {e}"))?;
    let text = trim_output(&out.stdout, &out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            format!("docker prune ({target}) failed")
        } else {
            text
        })
    }
}

pub fn inspect_container(id: &str) -> Result<DockerInspectInfo, String> {
    if !is_valid_id_or_name(id) {
        return Err("Invalid container ID".to_string());
    }
    let out = Command::new("docker")
        .args(["inspect", id])
        .output()
        .map_err(|e| format!("Failed to run docker inspect: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "docker inspect failed".to_string()
        } else {
            err
        });
    }
    let arr: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Failed to parse inspect JSON: {e}"))?;
    let Some(v) = arr.into_iter().next() else {
        return Err("Container not found".to_string());
    };

    let str_arr = |val: &serde_json::Value| -> String {
        val.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default()
    };

    let env = v["Config"]["Env"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let mounts = v["Mounts"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| InspectMount {
                    mount_type: m["Type"].as_str().unwrap_or("").to_string(),
                    source: m["Source"].as_str().unwrap_or("").to_string(),
                    destination: m["Destination"].as_str().unwrap_or("").to_string(),
                    rw: m["RW"].as_bool().unwrap_or(true),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut networks = Vec::new();
    if let Some(obj) = v["NetworkSettings"]["Networks"].as_object() {
        for (net_name, nv) in obj {
            networks.push(InspectNetwork {
                name: net_name.clone(),
                ip: nv["IPAddress"].as_str().unwrap_or("").to_string(),
                gateway: nv["Gateway"].as_str().unwrap_or("").to_string(),
                mac: nv["MacAddress"].as_str().unwrap_or("").to_string(),
            });
        }
    }

    Ok(DockerInspectInfo {
        id: short_id(v["Id"].as_str().unwrap_or(id)),
        name: v["Name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches('/')
            .to_string(),
        image: v["Config"]["Image"].as_str().unwrap_or("").to_string(),
        created: v["Created"].as_str().unwrap_or("").to_string(),
        state: v["State"]["Status"].as_str().unwrap_or("").to_string(),
        restart_policy: v["HostConfig"]["RestartPolicy"]["Name"]
            .as_str()
            .unwrap_or("no")
            .to_string(),
        working_dir: v["Config"]["WorkingDir"].as_str().unwrap_or("").to_string(),
        cmd: str_arr(&v["Config"]["Cmd"]),
        entrypoint: str_arr(&v["Config"]["Entrypoint"]),
        env,
        mounts,
        networks,
    })
}

fn find_executable(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn exec_container_shell(id: &str, name: &str) -> Result<String, String> {
    if !is_valid_id_or_name(id) {
        return Err("Invalid container ID".to_string());
    }
    let shell_cmd = format!(
        "docker exec -it {id} bash 2>/dev/null || docker exec -it {id} sh; echo ''; read -p 'Press Enter to close...' _"
    );
    let title = format!(
        "Docker · {}",
        if name.is_empty() { id } else { name }
    );

    let xfce_cmd = format!("sh -c '{shell_cmd}'");
    let candidates: &[(&str, Vec<&str>)] = &[
        ("ptyxis", vec!["--title", &title, "--", "sh", "-c", &shell_cmd]),
        ("gnome-terminal", vec!["--title", &title, "--", "sh", "-c", &shell_cmd]),
        ("kgx", vec!["--title", &title, "-e", "sh", "-c", &shell_cmd]),
        ("kitty", vec!["--title", &title, "sh", "-c", &shell_cmd]),
        ("alacritty", vec!["--title", &title, "-e", "sh", "-c", &shell_cmd]),
        ("wezterm", vec!["start", "--", "sh", "-c", &shell_cmd]),
        ("ghostty", vec!["-e", "sh", "-c", &shell_cmd]),
        ("foot", vec!["-T", &title, "sh", "-c", &shell_cmd]),
        ("konsole", vec!["-e", "sh", "-c", &shell_cmd]),
        ("xfce4-terminal", vec!["--title", &title, "-e", &xfce_cmd]),
        ("xterm", vec!["-T", &title, "-e", "sh", "-c", &shell_cmd]),
    ];

    for (bin, args) in candidates {
        if find_executable(bin) {
            Command::new(bin)
                .args(args)
                .spawn()
                .map_err(|e| format!("Failed to launch {bin}: {e}"))?;
            return Ok((*bin).to_string());
        }
    }

    Err("No supported terminal emulator found (ptyxis, gnome-terminal, kitty, alacritty, xterm).".to_string())
}

pub struct DockerAlertTracker {
    prev_states: HashMap<String, (String, String)>, // id -> (state, health)
    suppressed: HashMap<String, Instant>,           // id or project -> suppress until
    initialized: bool,
    seq: u64,
    recent: Vec<DockerAlert>,
}

impl DockerAlertTracker {
    pub fn new() -> Self {
        Self {
            prev_states: HashMap::new(),
            suppressed: HashMap::new(),
            initialized: false,
            seq: 0,
            recent: Vec::new(),
        }
    }

    pub fn suppress(&mut self, key: &str) {
        self.suppressed
            .insert(key.to_string(), Instant::now() + std::time::Duration::from_secs(15));
    }

    fn is_suppressed(&self, c: &DockerContainer, now: Instant) -> bool {
        if self.suppressed.get(&c.id).is_some_and(|t| *t > now) {
            return true;
        }
        if !c.compose_project.is_empty()
            && self
                .suppressed
                .get(&c.compose_project)
                .is_some_and(|t| *t > now)
        {
            return true;
        }
        false
    }

    pub fn process(&mut self, containers: &[DockerContainer]) -> Vec<DockerAlert> {
        let now = Instant::now();
        self.suppressed.retain(|_, until| *until > now);

        if self.initialized {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);

            for c in containers {
                if let Some((prev_state, prev_health)) = self.prev_states.get(&c.id) {
                    if !self.is_suppressed(c, now) {
                        // Crashed / exited unexpectedly
                        if prev_state == "running" && (c.state == "exited" || c.state == "dead") {
                            self.seq += 1;
                            let msg = format!("{} stopped unexpectedly ({})", c.name, c.status);
                            send_desktop_notification("Container Stopped", &msg);
                            self.recent.push(DockerAlert {
                                seq: self.seq,
                                id: c.id.clone(),
                                name: c.name.clone(),
                                kind: "crashed".to_string(),
                                message: msg,
                                ts,
                            });
                        } else if prev_health != "unhealthy" && c.health == "unhealthy" {
                            self.seq += 1;
                            let msg = format!("{} became unhealthy ({})", c.name, c.status);
                            send_desktop_notification("Container Unhealthy", &msg);
                            self.recent.push(DockerAlert {
                                seq: self.seq,
                                id: c.id.clone(),
                                name: c.name.clone(),
                                kind: "unhealthy".to_string(),
                                message: msg,
                                ts,
                            });
                        }
                    }
                }
            }
            if self.recent.len() > 20 {
                let drain = self.recent.len() - 20;
                self.recent.drain(0..drain);
            }
        }

        self.prev_states.clear();
        for c in containers {
            self.prev_states
                .insert(c.id.clone(), (c.state.clone(), c.health.clone()));
        }
        self.initialized = true;
        self.recent.clone()
    }
}

fn send_desktop_notification(title: &str, body: &str) {
    let _ = Command::new("notify-send")
        .args(["--app-name=MyNitro", "-u", "critical", title, body])
        .spawn();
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

use serde::Deserialize;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

const SOCKET: &str = "/var/run/docker.sock";

#[derive(Clone, Debug, Deserialize)]
pub struct Container {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Names")]
    pub names: Vec<String>,
    #[serde(rename = "Image")]
    pub image: String,
    #[serde(rename = "State")]
    pub state: String,
    #[serde(rename = "Status")]
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct ContainerView {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub state: String,
    pub mem_mb: u64,
    pub swap_mb: u64,
    pub limit_mb: u64,
    pub cpu_pct: f64,
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn decode_chunked(body: &[u8]) -> String {
    let mut output = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        let end = match find_bytes(&body[pos..], b"\r\n") {
            Some(v) => pos + v,
            None => break,
        };
        let line = String::from_utf8_lossy(&body[pos..end]);
        let size_text = line.split(';').next().unwrap_or("0").trim();
        let size = usize::from_str_radix(size_text, 16).unwrap_or(0);
        pos = end + 2;
        if size == 0 || pos + size > body.len() {
            break;
        }
        output.extend_from_slice(&body[pos..pos + size]);
        pos += size + 2;
    }
    String::from_utf8_lossy(&output).to_string()
}

fn request(method: &str, path: &str) -> Result<(u16, String), String> {
    let mut stream = UnixStream::connect(SOCKET).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let request_text = format!(
        "{} {} HTTP/1.1\r\nHost: docker\r\nConnection: close\r\nAccept: application/json\r\n\r\n",
        method, path
    );
    stream
        .write_all(request_text.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(size) => buffer.extend_from_slice(&chunk[..size]),
            Err(error)
                if error.kind() == ErrorKind::WouldBlock
                    || error.kind() == ErrorKind::Interrupted =>
            {
                break
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    let split = find_bytes(&buffer, b"\r\n\r\n").ok_or("invalid HTTP response")?;
    let headers = String::from_utf8_lossy(&buffer[..split]).to_string();
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let mut body = buffer[split + 4..].to_vec();
    if headers
        .to_lowercase()
        .contains("transfer-encoding: chunked")
    {
        body = decode_chunked(&body).into_bytes();
    }
    Ok((status, String::from_utf8_lossy(&body).to_string()))
}

pub fn clean_name(name: &str) -> String {
    name.trim_start_matches('/').to_string()
}

pub fn list(all: bool) -> Result<Vec<Container>, String> {
    let path = if all {
        "/containers/json?all=1"
    } else {
        "/containers/json?all=0"
    };
    let (status, body) = request("GET", path)?;
    if status >= 400 {
        return Err(format!("docker returned {}", status));
    }
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

fn cgroup_dir(id: &str) -> PathBuf {
    PathBuf::from(format!("/sys/fs/cgroup/system.slice/docker-{}.scope", id))
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn system_total_mb() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse::<u64>().ok())
        })
        .unwrap_or(0)
        / 1024
}

fn read_limit_mb(dir: &Path) -> u64 {
    match fs::read_to_string(dir.join("memory.max")) {
        Ok(text) => match text.trim() {
            "max" => system_total_mb(),
            value => value.parse::<u64>().unwrap_or(0) / (1024 * 1024),
        },
        Err(_) => 0,
    }
}

fn cpu_usage_usec(dir: &Path) -> Option<u64> {
    let text = fs::read_to_string(dir.join("cpu.stat")).ok()?;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("usage_usec ") {
            return value.parse::<u64>().ok();
        }
    }
    None
}

pub fn views() -> Result<Vec<ContainerView>, String> {
    let containers = list(false)?;
    let mut collected = Vec::new();
    for container in containers {
        let dir = cgroup_dir(&container.id);
        let mem_mb = read_u64(&dir.join("memory.current")).unwrap_or(0) / (1024 * 1024);
        let swap_mb = read_u64(&dir.join("memory.swap.current")).unwrap_or(0) / (1024 * 1024);
        let limit_mb = read_limit_mb(&dir);
        let cpu_before = cpu_usage_usec(&dir).unwrap_or(0);
        collected.push((container, mem_mb, swap_mb, limit_mb, cpu_before));
    }
    thread::sleep(Duration::from_millis(200));
    let cpus = thread::available_parallelism()
        .map(|v| v.get() as f64)
        .unwrap_or(1.0);
    let mut result = Vec::new();
    for (container, mem_mb, swap_mb, limit_mb, cpu_before) in collected {
        let dir = cgroup_dir(&container.id);
        let cpu_after = cpu_usage_usec(&dir).unwrap_or(cpu_before);
        let cpu_pct = cpu_after.saturating_sub(cpu_before) as f64 / 200_000.0 / cpus * 100.0;
        result.push(ContainerView {
            id: container.id,
            name: clean_name(container.names.first().map(String::as_str).unwrap_or("")),
            image: container.image,
            status: container.status,
            state: container.state,
            mem_mb,
            swap_mb,
            limit_mb,
            cpu_pct,
        });
    }
    result.sort_by_key(|a| std::cmp::Reverse(a.mem_mb));
    Ok(result)
}

fn resolve(name_or_id: &str, all: bool) -> Result<String, String> {
    let containers = list(all)?;
    let target = clean_name(name_or_id);
    for container in &containers {
        if container.id.starts_with(name_or_id) {
            return Ok(container.id.clone());
        }
        if container.names.iter().any(|n| clean_name(n) == target) {
            return Ok(container.id.clone());
        }
    }
    Err(format!("container not found: {}", name_or_id))
}

pub fn stop(name_or_id: &str) -> Result<(), String> {
    let id = resolve(name_or_id, false)?;
    let (status, _) = request("POST", &format!("/containers/{}/stop?t=5", id))?;
    if status == 204 || status == 304 {
        Ok(())
    } else {
        Err(format!("stop failed with {}", status))
    }
}

pub fn start(name_or_id: &str) -> Result<(), String> {
    let id = resolve(name_or_id, true)?;
    let (status, _) = request("POST", &format!("/containers/{}/start", id))?;
    if status == 204 || status == 304 {
        Ok(())
    } else {
        Err(format!("start failed with {}", status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chunked_body() {
        let body = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(decode_chunked(body), "hello world");
    }

    #[test]
    fn cleans_container_name() {
        assert_eq!(clean_name("/ollama"), "ollama");
    }
}

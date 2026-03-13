use anyhow::{Result, anyhow};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    Synced,
    NotSynced { details: Vec<String> },
    Error(String),
}

pub async fn get_remote_urls(repo_path: &str) -> Result<Vec<(String, String)>> {
    let output = Command::new("git")
        .current_dir(repo_path)
        .arg("remote")
        .arg("-v")
        .output()
        .await?;

    if !output.status.success() {
        return Err(anyhow!("Failed to get remote URLs for {}", repo_path));
    }

    let stdout = String::from_utf8(output.stdout)?;
    let mut remotes_map = HashMap::new();

    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let name = parts[0].to_string();
            let url = parts[1].to_string();
            remotes_map.insert(name, url);
        }
    }

    let mut result: Vec<(String, String)> = remotes_map.into_iter().collect();
    result.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(result)
}

pub async fn get_remotes(repo_path: &str) -> Result<Vec<String>> {
    let output = Command::new("git")
        .current_dir(repo_path)
        .arg("remote")
        .output()
        .await?;

    if !output.status.success() {
        return Err(anyhow!("Failed to get remotes for {}", repo_path));
    }

    let stdout = String::from_utf8(output.stdout)?;
    let remotes: Vec<String> = stdout
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    Ok(remotes)
}

pub async fn fetch_all(repo_path: &str) -> Result<()> {
    let status = Command::new("git")
        .current_dir(repo_path)
        .args(["fetch", "--all", "--tags"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .await?;

    if !status.success() {
        return Err(anyhow!("Failed to fetch all for {}", repo_path));
    }
    Ok(())
}

async fn ls_remote(repo_path: &str, remote: &str) -> Result<HashMap<String, String>> {
    let output = Command::new("git")
        .current_dir(repo_path)
        .args(["ls-remote", remote])
        .output()
        .await?;

    if !output.status.success() {
        return Err(anyhow!("Failed to ls-remote {} in {}", remote, repo_path));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut refs = HashMap::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 2 {
            let hash = parts[0].to_string();
            let refname = parts[1].to_string();
            // ignore peeled tags for simplicty or handle them, but let's just use them all
            refs.insert(refname, hash);
        }
    }
    Ok(refs)
}

async fn show_local_refs(repo_path: &str) -> Result<HashMap<String, String>> {
    let output = Command::new("git")
        .current_dir(repo_path)
        .arg("show-ref")
        .output()
        .await?;

    if !output.status.success() {
        return Ok(HashMap::new());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut refs = HashMap::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 2 {
            let hash = parts[0].to_string();
            let refname = parts[1].to_string();
            refs.insert(refname, hash);
        }
    }
    Ok(refs)
}

async fn check_ahead_behind(repo_path: &str, hash_a: &str, hash_b: &str) -> Result<(usize, usize)> {
    let output = Command::new("git")
        .current_dir(repo_path)
        .args([
            "rev-list",
            "--left-right",
            "--count",
            &format!("{}...{}", hash_a, hash_b),
        ])
        .output()
        .await?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parts: Vec<&str> = stdout.split_whitespace().collect();
        if parts.len() == 2
            && let (Ok(behind), Ok(ahead)) = (parts[0].parse::<usize>(), parts[1].parse::<usize>())
        {
            return Ok((behind, ahead));
        }
    }
    Err(anyhow!("rev-list failed"))
}

pub async fn check_sync_status(repo_path: &str) -> SyncStatus {
    let path = std::path::Path::new(repo_path);
    if !path.exists() {
        return SyncStatus::Error("Repository not found".to_string());
    }

    let mut remotes = match get_remotes(repo_path).await {
        Ok(r) => r,
        Err(e) => return SyncStatus::Error(e.to_string()),
    };
    remotes.push("local".to_string());

    if remotes.len() <= 1 {
        return SyncStatus::Error("No remotes configured".to_string());
    }

    let mut remote_refs = HashMap::new();
    for r in &remotes {
        let refs = if r == "local" {
            show_local_refs(repo_path).await.unwrap_or_default()
        } else {
            match ls_remote(repo_path, r).await {
                Ok(refs) => refs,
                Err(e) => return SyncStatus::Error(e.to_string()),
            }
        };
        remote_refs.insert(r.clone(), refs);
    }

    let mut all_refs = HashSet::new();
    for refs in remote_refs.values() {
        for k in refs.keys() {
            if k != "HEAD"
                && !k.ends_with("^{}")
                && (k.starts_with("refs/heads/") || k.starts_with("refs/tags/"))
            {
                all_refs.insert(k.clone());
            }
        }
    }

    let mut details = Vec::new();

    for refname in all_refs {
        let mut hashes = Vec::new();
        for r in &remotes {
            if let Some(h) = remote_refs.get(r).and_then(|m| m.get(&refname)) {
                hashes.push((r.clone(), h.clone()));
            } else {
                details.push(format!("{} missing on {}", refname, r));
            }
        }

        // If not all remotes share the exact same hash, it's not synced
        let first_hash = hashes.first().map(|(_, h)| h.clone()).unwrap_or_default();
        let mut differs = false;
        for (_, h) in &hashes {
            if h != &first_hash {
                differs = true;
                break;
            }
        }

        if differs && hashes.len() >= 2 {
            // Find a reference remote to compare others against. Prefer 'local' if present.
            let mut ref_idx = 0;
            if let Some(idx) = hashes.iter().position(|(r, _)| r == "local") {
                ref_idx = idx;
            }
            let (r1, h1) = &hashes[ref_idx];

            let mut any_compared = false;
            for (i, (r2, h2)) in hashes.iter().enumerate() {
                if i == ref_idx || h1 == h2 {
                    continue;
                }
                any_compared = true;
                if let Ok((behind, ahead)) = check_ahead_behind(repo_path, h1, h2).await {
                    if behind > 0 && ahead == 0 {
                        details.push(format!(
                            "{r1} ahead of {r2} by {behind} commit(s) on {refname}"
                        ));
                    } else if ahead > 0 && behind == 0 {
                        details.push(format!(
                            "{r2} ahead of {r1} by {ahead} commit(s) on {refname}"
                        ));
                    } else {
                        details.push(format!(
                            "diverged {refname} for {r1} and {r2} (ahead {behind}, behind {ahead})"
                        ));
                    }
                } else {
                    details.push(format!("{refname} differs between {r1} and {r2}"));
                }
            }

            if !any_compared {
                details.push(format!("{refname} differs"));
            }
        }
    }

    if details.is_empty() {
        SyncStatus::Synced
    } else {
        SyncStatus::NotSynced { details }
    }
}

async fn update_local_ref(repo_path: &str, refname: &str, hash: &str) {
    if refname.starts_with("refs/heads/") {
        let branch = refname.strip_prefix("refs/heads/").unwrap();
        // check if this is the active branch
        let head_output = Command::new("git")
            .current_dir(repo_path)
            .args(["symbolic-ref", "-q", "HEAD"])
            .output()
            .await;

        let mut is_active = false;
        if let Ok(out) = head_output
            && String::from_utf8_lossy(&out.stdout).trim() == refname
        {
            is_active = true;
        }

        if is_active {
            let _ = Command::new("git")
                .current_dir(repo_path)
                .args(["reset", "--hard", hash])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        } else {
            let _ = Command::new("git")
                .current_dir(repo_path)
                .args(["branch", "-f", branch, hash])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        }
    } else if refname.starts_with("refs/tags/") {
        let tag = refname.strip_prefix("refs/tags/").unwrap();
        let _ = Command::new("git")
            .current_dir(repo_path)
            .args(["tag", "-f", tag, hash])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

pub async fn full_sync(repo_path: &str) -> Result<()> {
    let path = std::path::Path::new(repo_path);
    if !path.exists() {
        return Err(anyhow!("Repository not found"));
    }

    // 1. Fetch all to get latest objects locally
    fetch_all(repo_path).await?;

    let mut remotes = get_remotes(repo_path).await?;
    remotes.push("local".to_string());

    if remotes.len() <= 1 {
        return Ok(());
    }

    let mut remote_refs = HashMap::new();
    for r in &remotes {
        let refs = if r == "local" {
            show_local_refs(repo_path).await.unwrap_or_default()
        } else {
            ls_remote(repo_path, r).await.unwrap_or_default()
        };

        if !refs.is_empty() {
            remote_refs.insert(r.clone(), refs);
        }
    }

    let mut all_refs = HashSet::new();
    for refs in remote_refs.values() {
        for k in refs.keys() {
            if k != "HEAD"
                && !k.ends_with("^{}")
                && (k.starts_with("refs/heads/") || k.starts_with("refs/tags/"))
            {
                all_refs.insert(k.clone());
            }
        }
    }

    // Determine the most ahead hash for each ref
    // Create local branches / tags pointing to the most ahead hash
    // Then push all out
    for refname in all_refs {
        let mut target_hash: Option<String> = None;
        for r in &remotes {
            if let Some(h) = remote_refs.get(r).and_then(|m| m.get(&refname)) {
                if let Some(th) = target_hash.as_ref() {
                    // Check if h is ahead of target_hash
                    if let Ok((behind, ahead)) = check_ahead_behind(repo_path, th, h).await
                        && ahead > 0
                        && behind == 0
                    {
                        target_hash = Some(h.clone());
                    }
                    // if diverged we just pick one or skip. Currently we forcefully sync?
                    // If diverged but ahead > behind, maybe take h?
                    // Let's stick with fast forward checks or simply taking the new one
                } else {
                    target_hash = Some(h.clone());
                }
            }
        }

        if let Some(h) = target_hash {
            let local_is_current = remote_refs
                .get("local")
                .and_then(|m| m.get(&refname))
                .is_some_and(|local_hash| local_hash == &h);

            if !local_is_current {
                update_local_ref(repo_path, &refname, &h).await;
            }
        }
    }

    // Now push --all and --tags to all remotes
    for r in &remotes {
        if r == "local" {
            continue;
        }

        let _ = Command::new("git")
            .current_dir(repo_path)
            .args(["push", r, "--all"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;

        let _ = Command::new("git")
            .current_dir(repo_path)
            .args(["push", r, "--tags"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }

    Ok(())
}

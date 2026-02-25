use anyhow::{Result, anyhow};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    Synced,
    NotSynced { details: String },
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
    let remotes = match get_remotes(repo_path).await {
        Ok(r) => r,
        Err(e) => return SyncStatus::Error(e.to_string()),
    };

    if remotes.is_empty() {
        return SyncStatus::Error("No remotes configured".to_string());
    }

    if remotes.len() == 1 {
        // Technically synced if only one remote, but maybe they want at least two
        return SyncStatus::Synced;
    }

    let mut remote_refs = HashMap::new();
    for r in &remotes {
        match ls_remote(repo_path, r).await {
            Ok(refs) => {
                remote_refs.insert(r.clone(), refs);
            }
            Err(e) => return SyncStatus::Error(e.to_string()),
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
            // try to figure out who is ahead
            let (r1, h1) = &hashes[0];
            let (r2, h2) = &hashes[1];
            if let Ok((behind, ahead)) = check_ahead_behind(repo_path, h1, h2).await {
                if behind > 0 && ahead == 0 {
                    details.push(format!("{r2} ahead of {r1} on {refname}"));
                } else if ahead > 0 && behind == 0 {
                    details.push(format!("{r1} ahead of {r2} on {refname}"));
                } else {
                    details.push(format!("diverged {refname} for {r1} and {r2}"));
                }
            } else {
                details.push(format!("{refname} differs"));
            }
        }
    }

    if details.is_empty() {
        SyncStatus::Synced
    } else {
        SyncStatus::NotSynced {
            details: details[0].clone(),
        } // Simply show first issue
    }
}

pub async fn full_sync(repo_path: &str) -> Result<()> {
    // 1. Fetch all to get latest objects locally
    fetch_all(repo_path).await?;

    let remotes = get_remotes(repo_path).await?;
    if remotes.len() < 2 {
        return Ok(());
    }

    let mut remote_refs = HashMap::new();
    for r in &remotes {
        if let Ok(refs) = ls_remote(repo_path, r).await {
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
            // Update local branch/tag forcefully so we can push it
            if refname.starts_with("refs/heads/") {
                let branch = refname.strip_prefix("refs/heads/").unwrap();
                let _ = Command::new("git")
                    .current_dir(repo_path)
                    .args(["branch", "-f", branch, &h])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            } else if refname.starts_with("refs/tags/") {
                let tag = refname.strip_prefix("refs/tags/").unwrap();
                let _ = Command::new("git")
                    .current_dir(repo_path)
                    .args(["tag", "-f", tag, &h])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
        }
    }

    // Now push --all and --tags to all remotes
    for r in &remotes {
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

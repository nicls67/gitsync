# GitSync

GitSync is a lightweight, customizable Rust Terminal User Interface (TUI) application designed to manage and synchronize multiple local Git repositories. Its primary goal is to ensure that all configured remote destinations (e.g., origin, upstream, or backup remotes) for a set of repositories are strictly identical regarding their branches and tags.

Unlike standard Git commands which focus on your local working copy, GitSync is designed for parity: it can forcefully ensure that Remote A and Remote B carry the exact same history, pulling the most ahead commits locally and pushing them everywhere.

## Features

- **Multi-Repository Tracking:** Monitor numerous local repositories from a single YAML configuration file.
- **Strict Parity Checks:** Deeply fetches all remotes and compares commit hashes across every single `refs/heads` (branches) and `refs/tags` (tags) to detect divergence.
- **Smart Synchronization:** When syncing, GitSync intelligently determines which remote is the most up-to-date for each divergent branch/tag, pulls that history, and forcefully synchronizes all other remotes to match (`git push --all` && `git push --tags`).
- **Interactive TUI:** Built with `ratatui`, offering an intuitive interface to browse repositories, parse out-of-sync details, and view remote URLs.

## Installation

Ensure you have Rust and Cargo installed, then clone the repository and build:

```bash
git clone <your-repo-url>/gitsync
cd gitsync
cargo build --release
```

You can then move the binary from `target/release/gitsync` to somewhere in your `$PATH`.

## Configuration

GitSync requires a simple YAML configuration file containing the absolute paths to the local git repositories you wish to track.

By default, GitSync looks for this file at:
`~/.config/gitsync/config.yaml`

**Example `config.yaml`**
```yaml
repositories:
  - "/home/user/Documents/GitHub/project-a"
  - "/home/user/Documents/GitHub/project-b"
  - "/var/www/my-website"
```

## Usage

Simply run the application in your terminal:

```bash
gitsync
```

Alternatively, you can provide a custom path to a configuration file:

```bash
gitsync /path/to/my_custom_config.yaml
```

### Keybindings

When the UI is active, use the following keys to navigate:

- `j` or `Down Arrow`: Focus the next repository in the list.
- `k` or `Up Arrow`: Focus the previous repository in the list.
- `r`: Force refresh the status of all tracked repositories (fetches from all remotes).
- `s`: Trigger a full **Sync** on the currently selected repository.
- `q` or `Esc`: Quit the application.

## Synchronization Behavior (What happens when I press 's'?)

When you trigger a sync for a repository, GitSync does the following:
1. Performs a `git fetch --all --tags` to update the local tracking branches.
2. Identifies all divergeces across your remotes for every branch and tag.
3. Automatically evaluates which remote has the most advanced commit history using `git rev-list`.
4. Fast-forwards the local branch/tag to point to this most advanced commit.
5. Pushes the aligned state to all configured remotes using `git push <remote> --all` and `git push <remote> --tags`.
6. Automatically refreshes the repository status on the UI to confirm parity.

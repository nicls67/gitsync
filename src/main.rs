mod app;
mod config;
mod git;
mod ui;

use anyhow::Result;
use app::App;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::{io, time::Duration};
use tokio::sync::mpsc;

#[derive(Debug)]
enum AppEvent {
    Input(event::KeyEvent),
    Tick,
    StatusUpdate {
        repo_path: String,
        status: git::SyncStatus,
    },
    RemotesUpdate {
        repo_path: String,
        remote_urls: Vec<(String, String)>,
    },
    CommandComplete {
        repo_path: String,
        result: Result<()>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let custom_config_path = std::env::args().nth(1);

    // 1. Load config
    let config = match config::load_config(custom_config_path.clone()) {
        Ok(c) => c,
        Err(e) => {
            println!("Configuration Error: {}", e);
            if let Some(p) = custom_config_path {
                println!("Please ensure {} is valid.", p);
            } else {
                println!("Please ensure ~/.config/gitsync/config.yaml is valid.");
            }
            return Ok(());
        }
    };

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(config);

    let res = run_app(&mut terminal, &mut app).await;

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        println!("{:?}", err);
    }
    Ok(())
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<AppEvent>(100);

    // Spawn input thread
    let tx_clone = tx.clone();
    tokio::spawn(async move {
        loop {
            if let Ok(true) = event::poll(Duration::from_millis(250)) {
                if let Ok(Event::Key(key)) = event::read()
                    && tx_clone.send(AppEvent::Input(key)).await.is_err()
                {
                    return;
                }
            } else if tx_clone.send(AppEvent::Tick).await.is_err() {
                return;
            }
        }
    });

    // Initial check
    app.is_loading = true;
    for repo in &app.repositories {
        let repo_path = repo.path.clone();
        let tx_c = tx.clone();
        tokio::spawn(async move {
            let status = git::check_sync_status(&repo_path).await;
            let _ = tx_c
                .send(AppEvent::StatusUpdate {
                    repo_path: repo_path.clone(),
                    status,
                })
                .await;
            if let Ok(urls) = git::get_remote_urls(&repo_path).await {
                let _ = tx_c
                    .send(AppEvent::RemotesUpdate {
                        repo_path,
                        remote_urls: urls,
                    })
                    .await;
            }
        });
    }

    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        if let Some(e) = rx.recv().await {
            match e {
                AppEvent::Input(key) => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => {
                        app.should_quit = true;
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.next();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.previous();
                    }
                    KeyCode::Char('f') => {
                        // Refresh all
                        app.is_loading = true;
                        app.error_msg = None;
                        for repo in &mut app.repositories {
                            repo.status = None;
                            repo.remote_urls = None;
                            let repo_path = repo.path.clone();
                            let tx_c = tx.clone();
                            tokio::spawn(async move {
                                let status = git::check_sync_status(&repo_path).await;
                                let _ = tx_c
                                    .send(AppEvent::StatusUpdate {
                                        repo_path: repo_path.clone(),
                                        status,
                                    })
                                    .await;
                                if let Ok(urls) = git::get_remote_urls(&repo_path).await {
                                    let _ = tx_c
                                        .send(AppEvent::RemotesUpdate {
                                            repo_path,
                                            remote_urls: urls,
                                        })
                                        .await;
                                }
                            });
                        }
                    }
                    KeyCode::Char('s') => {
                        // Sync
                        let selected_repo = app.get_selected_repo().map(|r| r.path.clone());
                        if let Some(repo_path) = selected_repo {
                            app.is_loading = true;
                            app.error_msg = None;
                            let tx_c = tx.clone();
                            tokio::spawn(async move {
                                let res = git::full_sync(&repo_path).await;
                                let _ = tx_c
                                    .send(AppEvent::CommandComplete {
                                        repo_path,
                                        result: res,
                                    })
                                    .await;
                            });
                        }
                    }
                    _ => {}
                },
                AppEvent::Tick => {}
                AppEvent::StatusUpdate { repo_path, status } => {
                    if let Some(r) = app.repositories.iter_mut().find(|x| x.path == repo_path) {
                        r.status = Some(status);
                    }
                    // Set is_loading to false only if all repos have status and remotes
                    if app
                        .repositories
                        .iter()
                        .all(|r| r.status.is_some() && r.remote_urls.is_some())
                    {
                        app.is_loading = false;
                    }
                }
                AppEvent::RemotesUpdate {
                    repo_path,
                    remote_urls,
                } => {
                    if let Some(r) = app.repositories.iter_mut().find(|x| x.path == repo_path) {
                        r.remote_urls = Some(remote_urls);
                    }
                    // Set is_loading to false only if all repos have status and remotes
                    if app
                        .repositories
                        .iter()
                        .all(|r| r.status.is_some() && r.remote_urls.is_some())
                    {
                        app.is_loading = false;
                    }
                }
                AppEvent::CommandComplete { repo_path, result } => {
                    app.is_loading = false;
                    match result {
                        Ok(_) => {
                            app.error_msg = None;
                            app.is_loading = true; // Wait for status checkout
                            // Re-check status for this repo to reflect the sync
                            let tx_c = tx.clone();
                            tokio::spawn(async move {
                                let status = git::check_sync_status(&repo_path).await;
                                let _ = tx_c
                                    .send(AppEvent::StatusUpdate {
                                        repo_path: repo_path.clone(),
                                        status,
                                    })
                                    .await;
                                if let Ok(urls) = git::get_remote_urls(&repo_path).await {
                                    let _ = tx_c
                                        .send(AppEvent::RemotesUpdate {
                                            repo_path,
                                            remote_urls: urls,
                                        })
                                        .await;
                                }
                            });
                        }
                        Err(e) => {
                            app.error_msg = Some(format!("Error: {}", e));
                        }
                    }
                }
            }
        }

        if app.should_quit {
            return Ok(());
        }
    }
}

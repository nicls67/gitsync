use crate::app::App;
use crate::git::SyncStatus;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

pub fn draw(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(3),
                Constraint::Min(5),
                Constraint::Length(4),
                Constraint::Length(3),
            ]
            .as_ref(),
        )
        .split(f.area());

    // 1. Title
    let title = Paragraph::new(" Gitsync - Multi-Repo Sync Tracker ")
        .block(Block::default().borders(Borders::ALL).title("App"))
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );
    f.render_widget(title, chunks[0]);

    // 2. Repositories List
    let items: Vec<ListItem> = app
        .repositories
        .iter()
        .map(|r| {
            let status_text = match &r.status {
                Some(SyncStatus::Synced) => {
                    Span::styled(" [OK] Synced", Style::default().fg(Color::Green))
                }
                Some(SyncStatus::NotSynced { details }) => Span::styled(
                    format!(" [!] Not Synced ({} issues)", details.len()),
                    Style::default().fg(Color::Yellow),
                ),
                Some(SyncStatus::Error(e)) => Span::styled(
                    format!(" [X] Error: {}", e),
                    Style::default().fg(Color::Red),
                ),
                None => Span::styled(" [~] Checking...", Style::default().fg(Color::DarkGray)),
            };

            let name_span = Span::raw(format!("{:<20}", r.name));
            ListItem::new(Line::from(vec![name_span, status_text]))
        })
        .collect();

    let repos_list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title("Repositories"))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol(">> ");

    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)].as_ref())
        .split(chunks[1]);

    f.render_stateful_widget(repos_list, main_chunks[0], &mut app.list_state);

    let details_str = if let Some(repo) = app.get_selected_repo() {
        match &repo.status {
            Some(SyncStatus::Error(e)) => format!(
                "Remotes unavailable (repository error).\n\nPath:\n{}\n\nError Details:\n{}",
                repo.path, e
            ),
            Some(SyncStatus::NotSynced { details }) => {
                let mut s = format!("Sync Issues ({}):\n\n", details.len());
                for d in details {
                    s.push_str(&format!("- {}\n", d));
                }

                s.push('\n');

                if let Some(urls) = &repo.remote_urls {
                    s.push_str(&format!("Remotes ({}):\n\n", urls.len()));
                    for (name, url) in urls {
                        s.push_str(&format!("{}: {}\n", name, url));
                    }
                }
                s
            }
            _ => {
                if let Some(urls) = &repo.remote_urls {
                    let mut s = format!("Remotes ({}):\n\n", urls.len());
                    for (name, url) in urls {
                        s.push_str(&format!("{}: {}\n", name, url));
                    }
                    s
                } else {
                    "Loading remotes...".to_string()
                }
            }
        }
    } else {
        "No repository selected.".to_string()
    };

    let details_p = Paragraph::new(details_str)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Repository Details"),
        )
        .style(Style::default().fg(Color::White))
        .wrap(Wrap { trim: true });

    f.render_widget(details_p, main_chunks[1]);

    // 3. Status/Error messages
    let status_str = if app.is_loading {
        "Processing..."
    } else if let Some(err) = &app.error_msg {
        err.as_str()
    } else {
        "Idle."
    };

    let status_color = if app.is_loading {
        Color::Yellow
    } else if app.error_msg.is_some() {
        Color::Red
    } else {
        Color::Green
    };

    let status_p = Paragraph::new(status_str)
        .block(Block::default().borders(Borders::ALL).title("Status"))
        .style(Style::default().fg(status_color))
        .wrap(Wrap { trim: true });
    f.render_widget(status_p, chunks[2]);

    // 4. Footer Help
    let help_text = "q: Quit | j/Down: Next | k/Up: Prev | r: Refresh All | s: Sync Selected";
    let help_p = Paragraph::new(help_text)
        .block(Block::default().borders(Borders::ALL).title("Help"))
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(help_p, chunks[3]);
}

use crate::config::Config;
use crate::git::SyncStatus;
use ratatui::widgets::ListState;

pub struct TrackedRepository {
    pub path: String,
    pub name: String,
    pub status: Option<SyncStatus>,
    pub remote_urls: Option<Vec<(String, String)>>,
}

pub struct App {
    pub repositories: Vec<TrackedRepository>,
    pub list_state: ListState,
    pub is_loading: bool,
    pub error_msg: Option<String>,
    pub should_quit: bool,
}

impl App {
    pub fn new(config: Config) -> Self {
        let mut repositories = Vec::new();

        for path in &config.repositories {
            let name = std::path::Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();

            repositories.push(TrackedRepository {
                path: path.clone(),
                name,
                status: None,
                remote_urls: None,
            });
        }

        let mut list_state = ListState::default();
        if !repositories.is_empty() {
            list_state.select(Some(0));
        }

        Self {
            repositories,
            list_state,
            is_loading: false,
            error_msg: None,
            should_quit: false,
        }
    }

    pub fn next(&mut self) {
        let i = match self.list_state.selected() {
            Some(i) => {
                if i >= self.repositories.len().saturating_sub(1) {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.list_state.select(Some(i));
    }

    pub fn previous(&mut self) {
        let i = match self.list_state.selected() {
            Some(i) => {
                if i == 0 {
                    self.repositories.len().saturating_sub(1)
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.list_state.select(Some(i));
    }

    pub fn get_selected_repo(&self) -> Option<&TrackedRepository> {
        self.list_state
            .selected()
            .and_then(|i| self.repositories.get(i))
    }
}

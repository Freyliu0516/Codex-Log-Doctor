//! Pure dashboard rendering used by the watch command.

use doctor_core::Finding;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::widgets::{Block, Borders, Paragraph};
use std::convert::Infallible;

#[derive(Debug, Clone)]
pub struct DashboardModel {
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub write_bytes_per_second: Option<f64>,
    pub findings: Vec<Finding>,
    pub skipped_samples: u64,
}

#[must_use]
pub fn render_text(model: &DashboardModel, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = infallible(Terminal::new(backend));
    infallible(terminal.draw(|frame| {
        let areas = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(5), Constraint::Min(3)])
            .split(frame.area());
        let summary = format!(
            "DB: {} bytes  WAL: {} bytes\nWrites: {}  skipped: {}",
            model.database_bytes,
            model.wal_bytes,
            model
                .write_bytes_per_second
                .map_or_else(|| "n/a".into(), |value| format!("{value:.0} B/s")),
            model.skipped_samples
        );
        frame.render_widget(
            Paragraph::new(summary).block(
                Block::default()
                    .title("Codex Log Doctor")
                    .borders(Borders::ALL),
            ),
            areas[0],
        );
        let findings = model
            .findings
            .iter()
            .map(|finding| format!("{:?}: {}", finding.severity, finding.title))
            .collect::<Vec<_>>()
            .join("\n");
        frame.render_widget(
            Paragraph::new(if findings.is_empty() {
                "No findings".into()
            } else {
                findings
            })
            .block(Block::default().title("Findings").borders(Borders::ALL)),
            areas[1],
        );
    }));
    let buffer = terminal.backend().buffer();
    let mut output = String::new();
    for y in 0..height {
        for x in 0..width {
            output.push_str(buffer[(x, y)].symbol());
        }
        output.push('\n');
    }
    output
}

fn infallible<T>(result: Result<T, Infallible>) -> T {
    match result {
        Ok(value) => value,
        Err(never) => match never {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_snapshot() {
        let output = render_text(
            &DashboardModel {
                database_bytes: 42,
                wal_bytes: 7,
                write_bytes_per_second: None,
                findings: Vec::new(),
                skipped_samples: 0,
            },
            60,
            12,
        );
        assert!(output.contains("Codex Log Doctor"));
        assert!(output.contains("42 bytes"));
    }
}

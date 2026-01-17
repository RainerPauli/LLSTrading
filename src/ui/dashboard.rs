// File: src/ui/dashboard.rs
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{prelude::*, widgets::*};
use tokio::sync::mpsc; // Import mpsc
use crate::common::app_state::AppState;

pub struct TuiEngine {
    state: Arc<Mutex<AppState>>,
    table_state: TableState,
    shutdown_tx: mpsc::Sender<()>, // Shutdown Channel
}

impl TuiEngine {
    pub fn new(state: Arc<Mutex<AppState>>, shutdown_tx: mpsc::Sender<()>) -> Self {
        Self { 
            state,
            table_state: TableState::default(),
            shutdown_tx,
        }
    }

    // Helper für Scrolling
    pub fn next(&mut self, count: usize) {
        let i = match self.table_state.selected() {
            Some(i) => {
                if i >= count - 1 { 0 } else { i + 1 }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
    }

    pub fn previous(&mut self, count: usize) {
        let i = match self.table_state.selected() {
            Some(i) => {
                if i == 0 { count - 1 } else { i - 1 }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
    }

    pub async fn run(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;

        loop {
            // State Lock nur kurz halten für Count
            let count = {
                let s = self.state.lock().unwrap();
                s.markets.len()
            };

            terminal.draw(|f| self.ui(f))?;

            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    match key.code {
                        KeyCode::Char('q') => {
                            // Send Shutdown Signal
                            let _ = self.shutdown_tx.send(()).await;
                            break;
                        },
                        KeyCode::Down => self.next(count), // Scroll Down
                        KeyCode::Up => self.previous(count), // Scroll Up
                        _ => {}
                    }
                }
            }
        }

        disable_raw_mode()?;
        execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
        terminal.show_cursor()?;
        Ok(())
    }

    fn ui(&mut self, f: &mut Frame) {
        let state = self.state.lock().unwrap();

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Stats Header
                Constraint::Min(10),   // Matrix (Scrollable)
                Constraint::Length(12),// Logs
            ])
            .split(f.size());

        // --- 1. GLOBAL STATS ---
        let win_rate = if state.stats.trades_count > 0 {
            (state.stats.wins as f64 / state.stats.trades_count as f64) * 100.0
        } else { 0.0 };

        let pnl_val = state.stats.total_pnl_usdt;
        let pnl_color = if pnl_val >= 0.0 { Color::Green } else { Color::Red };

        let stats_text = Line::from(vec![
            Span::styled(" PNL: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::styled(format!("${:.2} ", pnl_val), Style::default().fg(pnl_color).add_modifier(Modifier::BOLD)),
            Span::raw(" | "),
            Span::styled("TRADES: ", Style::default().fg(Color::Cyan)),
            Span::raw(format!("{} ", state.stats.trades_count)),
            Span::raw(" | "),
            Span::styled("WIN%: ", Style::default().fg(Color::Cyan)),
            Span::raw(format!("{:.1}% ", win_rate)),
            Span::raw(" | "),
            Span::styled("DD: ", Style::default().fg(Color::Red)),
            Span::raw(format!("${:.2} ", state.stats.max_drawdown)),
            Span::raw(" | "),
            Span::styled("BAL: ", Style::default().fg(Color::Green)),
            Span::raw(format!("${:.0} ", state.stats.wallet_balance)),
            Span::raw(" | "),
            Span::styled("AVAIL: ", Style::default().fg(Color::Yellow)),
            Span::raw(format!("${:.0} ", state.stats.available_balance)),
        ]);

        let header = Paragraph::new(stats_text)
            .block(Block::default().borders(Borders::ALL).title(" PERFORMANCE TELEMETRY "));
        f.render_widget(header, chunks[0]);

        // --- 2. MATRIX (SCROLLABLE) ---
        let mut rows = Vec::new();
        let mut sorted_keys: Vec<_> = state.markets.keys().collect();
        sorted_keys.sort();

        for sym in sorted_keys {
            if let Some(m) = state.markets.get(sym) {
                let imb_color = if m.imbalance < 0.2 { Color::Red } else if m.imbalance > 0.8 { Color::Green } else { Color::Gray };
                
                // Highlight active positions
                let (status_txt, row_style) = if m.position_active {
                    (format!("{:.2}%", m.pnl_pct * 100.0), Style::default().bg(Color::Rgb(30, 30, 60))) 
                } else {
                    ("FLAT".to_string(), Style::default())
                };
                
                let pnl_color = if m.pnl_pct > 0.0 { Color::Green } else if m.pnl_pct < 0.0 { Color::Red } else { Color::White };

                rows.push(Row::new(vec![
                    Cell::from(sym.as_str()).style(Style::default().add_modifier(Modifier::BOLD)),
                    Cell::from(format!("{:.4}", m.price)),
                    Cell::from(format!("{:.4}", m.spread)),
                    Cell::from(format!("{:.2}", m.imbalance)).style(Style::default().fg(imb_color)),
                    Cell::from(format!("{:.4}", m.volatility)), // New
                    Cell::from(format!("{:.2}", m.velocity)),   // New
                    Cell::from(m.signal.clone()).style(Style::default().fg(Color::Yellow)), // New
                    Cell::from(format!("{:.2}", m.confidence)), // New
                    Cell::from(status_txt).style(Style::default().fg(pnl_color)),
                ]).style(row_style));
            }
        }

        let table = Table::new(rows, [
            Constraint::Length(12), // Asset
            Constraint::Length(10), // Price
            Constraint::Length(10), // Spread
            Constraint::Length(8),  // Imbal
            Constraint::Length(10), // Vol
            Constraint::Length(10), // Vel
            Constraint::Length(12), // Signal
            Constraint::Length(6),  // Conf
            Constraint::Length(10), // PnL
        ])
        .header(Row::new(vec!["ASSET", "PRICE", "SPREAD", "IMBAL", "VOL", "VEL", "SIGNAL", "CONF", "PNL %"]).style(Style::default().fg(Color::Yellow)))
        .block(Block::default().borders(Borders::ALL).title(format!(" Active Markets ({}) - Use ↑/↓ ", state.markets.len())))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED)); // Highlight selected row
        
        // RENDER WITH STATE
        f.render_stateful_widget(table, chunks[1], &mut self.table_state);

        // --- 3. LOGS ---
        let logs: Vec<ListItem> = state.logs.iter().rev().take(12).map(|m| {
            let style = if m.contains("VACUUM") { Style::default().fg(Color::Magenta) }
                       else if m.contains("FILLED") { Style::default().fg(Color::Green) }
                       else if m.contains("CLOSED") { Style::default().fg(Color::Yellow) }
                       else if m.contains("ERROR") { Style::default().fg(Color::Red) }
                       else { Style::default().fg(Color::DarkGray) };
            ListItem::new(Line::from(Span::styled(m, style)))
        }).collect();
        
        f.render_widget(List::new(logs).block(Block::default().title(" Event Stream ").borders(Borders::ALL)), chunks[2]);
    }
}

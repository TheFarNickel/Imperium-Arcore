use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap};
use ratatui::Frame;
use ratatui_image::StatefulImage;

use crate::backend::featured::Category;
use crate::backend::runner::active_helper_name;
use crate::config::LayoutMode;
use crate::model::{InstalledFilter, PackageSource, PackageSummary, SourceFilter};
use crate::tui::icons::TuiIconCache;
use crate::tui::state::{ActiveTab, InputMode, TuiState};

fn source_color(source: &PackageSource) -> Color {
    match source {
        PackageSource::Aur => Color::Magenta,
        PackageSource::ChaoticAur => Color::Yellow,
        PackageSource::Official(_) => Color::Cyan,
        PackageSource::Flatpak(_) => Color::Rgb(77, 208, 189),
        PackageSource::AppImage => Color::Rgb(255, 163, 72),
    }
}

pub fn draw(frame: &mut Frame, state: &TuiState, icons: &mut TuiIconCache) {
    let use_sidebar = state.config.layout == LayoutMode::Sidebar;

    let mut constraints = Vec::new();
    if !use_sidebar {
        constraints.push(Constraint::Length(3));
    }
    constraints.push(Constraint::Min(10));
    if state.show_logs {
        constraints.push(Constraint::Length(9));
    }
    constraints.push(Constraint::Length(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(frame.area());

    let mut idx = 0;
    if !use_sidebar {
        draw_header(frame, state, icons.protocol_name(), chunks[idx]);
        idx += 1;
    }

    let body_area = chunks[idx];
    idx += 1;

    if use_sidebar && state.show_sidebar {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(25), Constraint::Min(20)])
            .split(body_area);
        draw_sidebar(frame, state, icons.protocol_name(), cols[0]);
        draw_active_tab(frame, state, icons, cols[1], false);
    } else {
        draw_active_tab(frame, state, icons, body_area, !use_sidebar);
    }

    if state.show_logs {
        draw_logs(frame, state, chunks[idx]);
        idx += 1;
    }
    draw_footer(frame, state, chunks[idx]);

    if state.show_settings {
        draw_settings_modal(frame, state);
    }
    if state.input_mode == InputMode::AddAppImage {
        draw_add_appimage_modal(frame, state);
    }
}

fn draw_active_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
    show_inline_categories: bool,
) {
    match state.tab {
        ActiveTab::Search => draw_search_tab(frame, state, icons, area, show_inline_categories),
        ActiveTab::Installed => draw_installed_tab(frame, state, icons, area),
        ActiveTab::AppImages => draw_appimages_tab(frame, state, icons, area),
        ActiveTab::Updates => draw_updates_tab(frame, state, area),
    }
}

fn draw_sidebar(frame: &mut Frame, state: &TuiState, proto_name: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" Arcore ({proto_name}) "))
        .border_style(Style::default().fg(Color::DarkGray));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "IMPERIUM ARCORE",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));

    let nav_item = |active: bool, label: String| -> Line<'static> {
        if active {
            Line::from(Span::styled(
                format!("▸ {label}"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ))
        } else {
            Line::from(Span::styled(
                format!("  {label}"),
                Style::default().fg(Color::Gray),
            ))
        }
    };

    lines.push(nav_item(state.tab == ActiveTab::Search, "[1] Explore".into()));
    lines.push(nav_item(
        state.tab == ActiveTab::Installed,
        "[2] Installed".into(),
    ));
    lines.push(nav_item(
        state.tab == ActiveTab::AppImages,
        format!("[3] AppImages ({})", state.appimages.len()),
    ));
    let upd_label = if state.updates.is_empty() {
        "[4] Updates".to_string()
    } else {
        format!("[4] Updates ({})", state.updates.len())
    };
    lines.push(nav_item(state.tab == ActiveTab::Updates, upd_label));

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "CATEGORIES (Tab)",
        Style::default()
            .fg(Color::DarkGray)
            .add_modifier(Modifier::BOLD),
    )));

    for (idx, cat) in Category::ALL.iter().enumerate() {
        let active =
            state.tab == ActiveTab::Search && state.in_discovery_mode && idx == state.category_idx;
        if active {
            lines.push(Line::from(Span::styled(
                format!("▸ {}", cat.label()),
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("  {}", cat.label()),
                Style::default().fg(Color::Gray),
            )));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("Helper: {}", active_helper_name(state.config.aur_helper)),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "[o] Settings  [b] Hide",
        Style::default().fg(Color::Yellow),
    )));

    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_header(frame: &mut Frame, state: &TuiState, proto_name: &str, area: Rect) {
    let updates_label = if state.updates.is_empty() {
        " [4] Updates ".to_string()
    } else {
        format!(" [4] Updates ({}) ", state.updates.len())
    };
    let titles = vec![
        Line::from(" [1] Explore "),
        Line::from(" [2] Installed "),
        Line::from(format!(" [3] AppImages ({}) ", state.appimages.len())),
        Line::from(updates_label),
    ];
    let selected = match state.tab {
        ActiveTab::Search => 0,
        ActiveTab::Installed => 1,
        ActiveTab::AppImages => 2,
        ActiveTab::Updates => 3,
    };

    let tabs = Tabs::new(titles)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" Imperium Arcore ({proto_name}) "))
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .select(selected)
        .style(Style::default().fg(Color::Gray))
        .highlight_style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );

    frame.render_widget(tabs, area);
}

fn draw_search_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
    show_inline_categories: bool,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let show_cat_bar = state.in_discovery_mode && show_inline_categories;
    let left_constraints = if show_cat_bar {
        vec![
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(5),
        ]
    } else {
        vec![Constraint::Length(3), Constraint::Min(5)]
    };

    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints(left_constraints)
        .split(cols[0]);

    let source_label = match state.source_filter {
        SourceFilter::All => "All",
        SourceFilter::Official => "Official",
        SourceFilter::Aur => "AUR",
        SourceFilter::Flatpak => "Flatpak",
    };

    let search_border = if state.input_mode == InputMode::Editing {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let search_text = if state.search_query.is_empty() && state.input_mode == InputMode::Normal {
        Span::styled(
            "Press / to search Official, AUR & Flatpak...",
            Style::default().fg(Color::DarkGray),
        )
    } else {
        let cursor = if state.input_mode == InputMode::Editing {
            "_"
        } else {
            ""
        };
        Span::styled(
            format!("{}{}", state.search_query, cursor),
            Style::default().fg(Color::White),
        )
    };

    let search_bar = Paragraph::new(Line::from(search_text)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" Search [Source: {source_label}] "))
            .border_style(search_border),
    );
    frame.render_widget(search_bar, left[0]);

    let list_area = if show_cat_bar {
        let mut cat_spans = Vec::new();
        for (idx, cat) in Category::ALL.iter().enumerate() {
            if idx > 0 {
                cat_spans.push(Span::raw(" "));
            }
            let style = if idx == state.category_idx {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            cat_spans.push(Span::styled(format!(" {} ", cat.label()), style));
        }
        let cat_bar = Paragraph::new(Line::from(cat_spans)).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Category (Tab / Shift+Tab) ")
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(cat_bar, left[1]);
        left[2]
    } else {
        left[1]
    };

    let title = if state.loading_search {
        " Packages (Loading...) "
    } else if state.loading_more {
        " Packages (Loading more...) "
    } else {
        " Packages "
    };

    draw_package_list(
        frame,
        &state.search_items,
        state.search_selected,
        state.loading_search,
        title,
        state.config.tui_icons,
        icons,
        list_area,
    );

    draw_detail_pane(frame, state, icons, cols[1]);
}

fn draw_installed_tab(frame: &mut Frame, state: &TuiState, icons: &mut TuiIconCache, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5)])
        .split(cols[0]);

    let filter_label = match state.installed_filter {
        InstalledFilter::All => "All",
        InstalledFilter::Official => "Official",
        InstalledFilter::Aur => "AUR",
        InstalledFilter::Flatpak => "Flatpak",
        InstalledFilter::AppImage => "AppImage",
        InstalledFilter::Explicit => "Explicit",
    };

    let border = if state.input_mode == InputMode::Editing {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let filter_span =
        if state.installed_filter_text.is_empty() && state.input_mode == InputMode::Normal {
            Span::styled(
                "Press / to filter installed...",
                Style::default().fg(Color::DarkGray),
            )
        } else {
            let cursor = if state.input_mode == InputMode::Editing {
                "_"
            } else {
                ""
            };
            Span::styled(
                format!("{}{}", state.installed_filter_text, cursor),
                Style::default().fg(Color::White),
            )
        };

    let filter_bar = Paragraph::new(Line::from(filter_span)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(
                " Installed [{filter_label} • {} pkgs] ",
                state.visible_installed.len()
            ))
            .border_style(border),
    );
    frame.render_widget(filter_bar, left[0]);

    let title = if state.loading_installed {
        " Installed (Loading...) "
    } else {
        " Installed ([x] Launch • [i] Remove) "
    };

    draw_package_list(
        frame,
        &state.visible_installed,
        state.installed_selected,
        state.loading_installed,
        title,
        state.config.tui_icons,
        icons,
        left[1],
    );

    draw_detail_pane(frame, state, icons, cols[1]);
}

fn draw_appimages_tab(frame: &mut Frame, state: &TuiState, icons: &mut TuiIconCache, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let title = format!(
        " Managed AppImages ({}) — [a] Import / GitHub Download  [x] Launch ",
        state.appimages.len()
    );

    draw_package_list(
        frame,
        &state.appimages,
        state.appimages_selected,
        false,
        &title,
        state.config.tui_icons,
        icons,
        cols[0],
    );

    draw_detail_pane(frame, state, icons, cols[1]);
}

fn draw_updates_tab(frame: &mut Frame, state: &TuiState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(if state.loading_updates {
            " Available Updates (Checking...) ".to_string()
        } else {
            format!(
                " Available Updates ({}) — [u] Update selected  [U] Update All  [r] Refresh ",
                state.updates.len()
            )
        })
        .border_style(Style::default().fg(Color::DarkGray));

    if state.loading_updates {
        let p = Paragraph::new("Checking Official, AUR, Flatpak, and AppImages for updates...")
            .block(block)
            .style(Style::default().fg(Color::Yellow));
        frame.render_widget(p, area);
        return;
    }

    if state.updates.is_empty() {
        let p = Paragraph::new(
            "System is up to date! Official, AUR, Flatpak, and AppImage packages are current.",
        )
        .block(block)
        .style(Style::default().fg(Color::Green));
        frame.render_widget(p, area);
        return;
    }

    let items: Vec<ListItem> = state
        .updates
        .iter()
        .map(|u| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("[{}] ", u.source.label()),
                    Style::default().fg(source_color(&u.source)),
                ),
                Span::styled(
                    format!("{:<28} ", u.name),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(&u.old_version, Style::default().fg(Color::DarkGray)),
                Span::styled(" → ", Style::default().fg(Color::Yellow)),
                Span::styled(&u.new_version, Style::default().fg(Color::Green)),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(block)
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(45, 58, 74))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut list_state = ListState::default();
    list_state.select(Some(state.updates_selected));
    frame.render_stateful_widget(list, area, &mut list_state);
}

fn draw_package_list(
    frame: &mut Frame,
    items: &[PackageSummary],
    selected: usize,
    loading: bool,
    title: &str,
    show_icons: bool,
    icons: &mut TuiIconCache,
    area: Rect,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::DarkGray));

    if loading && items.is_empty() {
        let p = Paragraph::new("Loading...")
            .block(block)
            .style(Style::default().fg(Color::Yellow));
        frame.render_widget(p, area);
        return;
    }

    if items.is_empty() {
        let p = Paragraph::new("No packages found.")
            .block(block)
            .style(Style::default().fg(Color::DarkGray));
        frame.render_widget(p, area);
        return;
    }

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let row_height: u16 = 3;
    let visible_rows = (inner.height / row_height).max(1) as usize;
    let clamped_sel = selected.min(items.len().saturating_sub(1));

    let start = if clamped_sel >= visible_rows {
        clamped_sel + 1 - visible_rows
    } else {
        0
    };
    let end = (start + visible_rows).min(items.len());

    for (slot, idx) in (start..end).enumerate() {
        let pkg = &items[idx];
        let is_selected = idx == clamped_sel;
        let y = inner.y + (slot as u16) * row_height;
        if y + 2 > inner.y + inner.height {
            break;
        }
        let row_rect = Rect::new(inner.x, y, inner.width, 2);

        let bg = if is_selected {
            Color::Rgb(42, 54, 70)
        } else {
            Color::Reset
        };

        let icon_w: u16 = if inner.width >= 20 { 5 } else { 0 };
        let icon_rect = Rect::new(row_rect.x + 1, row_rect.y, icon_w.saturating_sub(1), 2);
        let text_rect = Rect::new(
            row_rect.x + icon_w + 1,
            row_rect.y,
            row_rect.width.saturating_sub(icon_w + 1),
            2,
        );

        if is_selected {
            let bg_fill = Paragraph::new("").style(Style::default().bg(bg));
            frame.render_widget(bg_fill, row_rect);
        }

        if icon_w > 0 {
            if let Some(proto) = if show_icons {
                icons.get_list_protocol(&pkg.id, pkg.icon_hint.as_deref())
            } else {
                None
            } {
                frame.render_stateful_widget(StatefulImage::default(), icon_rect, proto);
            } else {
                let badge = Paragraph::new(Line::from(Span::styled(
                    format!(" {} ", pkg.monogram()),
                    Style::default()
                        .fg(Color::Cyan)
                        .bg(if is_selected {
                            Color::Rgb(56, 72, 92)
                        } else {
                            Color::Rgb(34, 42, 54)
                        })
                        .add_modifier(Modifier::BOLD),
                )));
                frame.render_widget(badge, icon_rect);
            }
        }

        let mut line1 = Vec::new();
        if is_selected {
            line1.push(Span::styled("▸ ", Style::default().fg(Color::Cyan)));
        }
        line1.push(Span::styled(
            pkg.name.clone(),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ));
        line1.push(Span::raw(" "));
        line1.push(Span::styled(
            format!("[{}]", pkg.source.label()),
            Style::default().fg(source_color(&pkg.source)),
        ));
        line1.push(Span::raw(" "));
        line1.push(Span::styled(
            pkg.version.clone(),
            Style::default().fg(Color::DarkGray),
        ));
        if pkg.installed {
            line1.push(Span::raw(" "));
            line1.push(Span::styled("[✓]", Style::default().fg(Color::Green)));
        }
        if let Some(votes) = pkg.votes {
            let label = if pkg.source.is_flatpak() {
                format!(" {votes}/mo")
            } else {
                format!(" ★ {votes}")
            };
            line1.push(Span::styled(label, Style::default().fg(Color::Yellow)));
        }

        let desc = if pkg.description.is_empty() {
            "No description".to_string()
        } else {
            pkg.description.clone()
        };

        let text = Paragraph::new(vec![
            Line::from(line1),
            Line::from(Span::styled(desc, Style::default().fg(Color::Gray))),
        ])
        .style(Style::default().bg(bg));

        frame.render_widget(text, text_rect);
    }
}

fn draw_detail_pane(frame: &mut Frame, state: &TuiState, icons: &mut TuiIconCache, area: Rect) {
    let title = if state.show_pkgbuild {
        " PKGBUILD ([p] Back • [J/K] Scroll) "
    } else {
        " Package Details ([x] Launch • [i] Install/Rm • [p] PKGBUILD • [J/K] Scroll) "
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::DarkGray));

    if state.loading_detail {
        let p = Paragraph::new("Loading package details...")
            .block(block)
            .style(Style::default().fg(Color::Yellow));
        frame.render_widget(p, area);
        return;
    }

    let Some(ref detail) = state.detail else {
        let empty_lines = vec![Line::from(Span::styled(
            "Select a package to inspect metadata, permissions, AppImage settings, or PKGBUILD.",
            Style::default().fg(Color::DarkGray),
        ))];
        let p = Paragraph::new(empty_lines)
            .block(block)
            .wrap(Wrap { trim: false });
        frame.render_widget(p, area);
        return;
    };

    if state.show_pkgbuild {
        let content = if state.loading_pkgbuild {
            "Fetching PKGBUILD from AUR...".to_string()
        } else {
            state
                .pkgbuild_text
                .clone()
                .unwrap_or_else(|| "PKGBUILD not available.".to_string())
        };
        let p = Paragraph::new(content)
            .block(block)
            .wrap(Wrap { trim: false })
            .scroll((state.detail_scroll, 0))
            .style(Style::default().fg(Color::Rgb(210, 220, 230)));
        frame.render_widget(p, area);
        return;
    }

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(1)])
        .split(inner);

    let header_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(8), Constraint::Min(10)])
        .split(sections[0]);

    let icon_box = Rect::new(header_cols[0].x + 1, header_cols[0].y, 6, 3);
    if let Some(proto) = if state.config.tui_icons {
        icons.get_detail_protocol(&detail.summary.id, detail.summary.icon_hint.as_deref())
    } else {
        None
    } {
        frame.render_stateful_widget(StatefulImage::default(), icon_box, proto);
    } else {
        let mono = Paragraph::new(Line::from(Span::styled(
            format!("  {}  ", detail.summary.monogram()),
            Style::default()
                .fg(Color::Cyan)
                .bg(Color::Rgb(34, 42, 54))
                .add_modifier(Modifier::BOLD),
        )));
        frame.render_widget(mono, icon_box);
    }

    let mut header_lines = vec![
        Line::from(Span::styled(
            &detail.summary.name,
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(
                format!(
                    "{} • {}",
                    detail.summary.version,
                    detail.summary.source.label()
                ),
                Style::default().fg(source_color(&detail.summary.source)),
            ),
            if detail.summary.installed {
                Span::styled("  [Installed]", Style::default().fg(Color::Green))
            } else {
                Span::styled("  [Not installed]", Style::default().fg(Color::DarkGray))
            },
        ]),
    ];

    if detail.summary.out_of_date.is_some() {
        header_lines.push(Line::from(Span::styled(
            "Flagged Out-of-Date on AUR",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    }

    frame.render_widget(Paragraph::new(header_lines), header_cols[1]);

    let mut lines: Vec<Line> = Vec::new();
    if !detail.summary.description.is_empty() {
        lines.push(Line::from(Span::styled(
            &detail.summary.description,
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(""));
    }

    let mut push_kv = |k: &str, v: String| {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{k:<16}: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(v, Style::default().fg(Color::Gray)),
        ]));
    };

    if detail.summary.id != detail.summary.name {
        push_kv("App ID", detail.summary.id.clone());
    }
    if let Some(ref ai) = detail.appimage {
        push_kv("File", ai.file_path.clone());
        push_kv("Desktop Entry", ai.desktop_path.clone());
        if !ai.exec_args.is_empty() {
            push_kv("Launch Args", ai.exec_args.clone());
        }
        if !ai.env_vars.is_empty() {
            push_kv("Env Vars", ai.env_vars.clone());
        }
    }
    if let Some(ref m) = detail.maintainer {
        push_kv("Maintainer", m.clone());
    }
    if !detail.licenses.is_empty() {
        push_kv("License", detail.licenses.join(", "));
    }
    if let Some(ref u) = detail.url {
        push_kv("Upstream URL", u.clone());
    }
    if let Some(v) = detail.summary.votes {
        push_kv(
            if detail.summary.source.is_flatpak() {
                "Monthly"
            } else {
                "Votes"
            },
            v.to_string(),
        );
    }
    if let Some(pop) = detail.summary.popularity {
        push_kv("Popularity", format!("{pop:.2}"));
    }
    if let Some(ref s) = detail.download_size {
        push_kv("Download Size", s.clone());
    }
    if let Some(ref s) = detail.installed_size {
        push_kv("Installed Size", s.clone());
    }
    if !detail.depends.is_empty() {
        push_kv("Dependencies", detail.depends.join(", "));
    }
    if !detail.permissions.is_empty() {
        lines.push(Line::from(Span::styled(
            "Permissions     :",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
        for perm in &detail.permissions {
            lines.push(Line::from(Span::styled(
                format!("  • {perm}"),
                Style::default().fg(Color::Gray),
            )));
        }
    }

    let p = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((state.detail_scroll, 0));
    frame.render_widget(p, sections[1]);
}

fn draw_logs(frame: &mut Frame, state: &TuiState, area: Rect) {
    let status_color = if state.task_running {
        Color::Yellow
    } else {
        Color::Green
    };
    let queued = if state.task_pending > 0 {
        format!(" (+{} queued)", state.task_pending)
    } else {
        String::new()
    };
    let title = format!(
        " Task Log: {}{queued} — [c] Cancel  [l] Hide ",
        state.task_status
    );

    let max_visible = area.height.saturating_sub(2) as usize;
    let start = state.logs.len().saturating_sub(max_visible);
    let lines: Vec<Line> = state.logs[start..]
        .iter()
        .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(Color::Gray))))
        .collect();

    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(status_color)),
    );
    frame.render_widget(p, area);
}

fn draw_footer(frame: &mut Frame, state: &TuiState, area: Rect) {
    let text = if let Some(ref notice) = state.status_notice {
        notice.clone()
    } else if state.show_settings {
        " [j/k] Select   [Enter/Space] Change   [Esc/o] Save & Close ".to_string()
    } else if state.input_mode == InputMode::AddAppImage {
        " Type local /path/to/file.AppImage OR GitHub owner/repo   [Enter] Add   [Esc] Cancel "
            .to_string()
    } else if state.input_mode == InputMode::Editing {
        " [Enter] Apply   [Esc] Done typing   [Backspace] Delete ".to_string()
    } else {
        " [b] Sidebar  [1-4] Tabs  [/] Search  [s] Source  [Tab] Cat  [x] Launch  [i] Inst/Rm  [a] Add AppImage  [o] Settings  [l] Logs  [q] Quit ".to_string()
    };

    let style = if state.status_notice.is_some() {
        Style::default().fg(Color::Black).bg(Color::Yellow)
    } else {
        Style::default().fg(Color::Gray).bg(Color::Rgb(28, 32, 38))
    };

    let p = Paragraph::new(text).style(style);
    frame.render_widget(p, area);
}

fn draw_settings_modal(frame: &mut Frame, state: &TuiState) {
    let area = frame.area();
    let w = 56u16.min(area.width.saturating_sub(4));
    let h = 12u16.min(area.height.saturating_sub(4));
    let popup = Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    );

    frame.render_widget(Clear, popup);

    let rows = [
        ("Navigation Layout", state.config.layout.label()),
        ("GUI Color Theme", state.config.theme.label()),
        ("AUR Helper", state.config.aur_helper.label()),
        ("Default Source", state.config.default_source.label()),
        (
            "TUI Graphical Icons",
            if state.config.tui_icons { "On" } else { "Off" },
        ),
    ];

    let mut lines = Vec::new();
    lines.push(Line::from(""));
    for (idx, (label, val)) in rows.iter().enumerate() {
        let selected = idx == state.settings_selected;
        let prefix = if selected { "▸ " } else { "  " };
        let style = if selected {
            Style::default()
                .fg(Color::Cyan)
                .bg(Color::Rgb(40, 52, 66))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        lines.push(Line::from(Span::styled(
            format!("{prefix}{label:<24}  < {val} >"),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Saved automatically to ~/.config/imperium-arcore/config.json",
        Style::default().fg(Color::DarkGray),
    )));

    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Settings ([Enter/Space] Toggle • [Esc/o] Close) ")
            .border_style(Style::default().fg(Color::Cyan)),
    );
    frame.render_widget(p, popup);
}

fn draw_add_appimage_modal(frame: &mut Frame, state: &TuiState) {
    let area = frame.area();
    let w = 64u16.min(area.width.saturating_sub(4));
    let h = 7u16.min(area.height.saturating_sub(4));
    let popup = Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    );

    frame.render_widget(Clear, popup);

    let lines = vec![
        Line::from(Span::styled(
            " Enter local .AppImage path OR GitHub repo (owner/repo):",
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!(" > {}_", state.add_appimage_input),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            " [Enter] Import / Download   [Esc] Cancel",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Add AppImage ")
            .border_style(Style::default().fg(Color::Yellow)),
    );
    frame.render_widget(p, popup);
}

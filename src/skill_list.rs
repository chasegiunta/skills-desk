//! The two browsing columns, both backed by `gpui_kit`'s `List`: source repos,
//! and the installed skills of the selected repo.

use std::collections::HashSet;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Sizable as _, StyledExt as _, h_flex,
    list::{ListDelegate, ListItem, ListState},
    v_flex,
};
use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Task, Window, div,
    prelude::FluentBuilder as _,
};

use crate::cli::InstalledSkill;

/// Which skills the skills column shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum RepoFilter {
    #[default]
    All,
    /// One source repo, by its lock-file name such as `owner/repo`.
    Source(String),
    /// Skills the lock file doesn't track.
    Local,
}

impl RepoFilter {
    pub fn for_skill(skill: &InstalledSkill) -> Self {
        match &skill.source {
            Some(source) => RepoFilter::Source(source.clone()),
            None => RepoFilter::Local,
        }
    }

    fn matches(&self, skill: &InstalledSkill) -> bool {
        match self {
            RepoFilter::All => true,
            RepoFilter::Source(source) => skill.source.as_deref() == Some(source.as_str()),
            RepoFilter::Local => skill.source.is_none(),
        }
    }

    fn id(&self) -> SharedString {
        match self {
            RepoFilter::All => "repo-all".into(),
            RepoFilter::Source(source) => format!("repo-{source}").into(),
            RepoFilter::Local => "repo-local".into(),
        }
    }
}

// ---- Repos column -----------------------------------------------------------

/// One entry in the repos column, with what `skills check` said about it.
#[derive(Clone)]
pub struct RepoRow {
    pub filter: RepoFilter,
    pub skills: usize,
    pub updates: usize,
    pub new_skills: usize,
}

impl RepoRow {
    fn title(&self) -> SharedString {
        match &self.filter {
            RepoFilter::All => "All skills".into(),
            RepoFilter::Source(source) => source.clone().into(),
            RepoFilter::Local => "Added by hand".into(),
        }
    }
}

#[derive(Default)]
pub struct RepoListDelegate {
    rows: Vec<RepoRow>,
    selected: Option<IndexPath>,
}

impl RepoListDelegate {
    pub fn set_rows(&mut self, rows: Vec<RepoRow>) {
        self.rows = rows;
    }

    pub fn filter_at(&self, ix: IndexPath) -> Option<&RepoFilter> {
        self.rows.get(ix.row).map(|row| &row.filter)
    }

    pub fn position_of(&self, filter: &RepoFilter) -> Option<IndexPath> {
        self.rows
            .iter()
            .position(|row| &row.filter == filter)
            .map(IndexPath::new)
    }
}

impl ListDelegate for RepoListDelegate {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.rows.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let row = self.rows.get(ix.row)?;
        let theme = cx.theme();
        let icon = match row.filter {
            RepoFilter::All => Lucide::Layers,
            RepoFilter::Source(_) => Lucide::Package,
            RepoFilter::Local => Lucide::Folder,
        };

        Some(
            ListItem::new(row.filter.id())
                .selected(self.selected == Some(ix))
                .py_1p5()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_start()
                        .child(
                            div()
                                .pt_0p5()
                                .text_color(theme.muted_foreground)
                                .child(Icon::new(icon).small()),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_sm().font_medium().truncate().child(row.title()))
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(match row.skills {
                                            1 => "1 skill".to_string(),
                                            n => format!("{n} skills"),
                                        })
                                        .when(row.updates > 0, |this| {
                                            this.child(
                                                h_flex()
                                                    .gap_0p5()
                                                    .text_color(theme.info)
                                                    .child(
                                                        Icon::new(Lucide::CircleArrowUp).xsmall(),
                                                    )
                                                    .child(row.updates.to_string()),
                                            )
                                        })
                                        .when(row.new_skills > 0, |this| {
                                            this.child(
                                                div()
                                                    .text_color(theme.success)
                                                    .child(format!("+{} new", row.new_skills)),
                                            )
                                        }),
                                ),
                        ),
                ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
    }
}

// ---- Skills column ----------------------------------------------------------

/// One row: the skill as the CLI reported it plus its SKILL.md description.
#[derive(Clone)]
pub struct SkillRow {
    pub skill: InstalledSkill,
    pub description: Option<SharedString>,
}

#[derive(Default)]
pub struct SkillListDelegate {
    rows: Vec<SkillRow>,
    filter: RepoFilter,
    /// Indexes into `rows` shown for the repo and query, in display order.
    matches: Vec<usize>,
    updates: HashSet<String>,
    query: String,
    selected: Option<IndexPath>,
    loading: bool,
}

impl SkillListDelegate {
    pub fn set_rows(&mut self, rows: Vec<SkillRow>, filter: RepoFilter, updates: HashSet<String>) {
        self.rows = rows;
        self.filter = filter;
        self.updates = updates;
        self.apply();
    }

    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    /// The skill shown at a list position, if any.
    pub fn skill_at(&self, ix: IndexPath) -> Option<&InstalledSkill> {
        self.matches
            .get(ix.row)
            .and_then(|&row| self.rows.get(row))
            .map(|row| &row.skill)
    }

    /// The list position of the skill with this name, if it is visible.
    pub fn position_of(&self, name: &str) -> Option<IndexPath> {
        self.matches
            .iter()
            .position(|&row| self.rows[row].skill.name == name)
            .map(IndexPath::new)
    }

    fn apply(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.matches = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.filter.matches(&row.skill))
            .filter(|(_, row)| {
                query.is_empty()
                    || row.skill.name.to_lowercase().contains(&query)
                    || row
                        .skill
                        .source
                        .as_deref()
                        .is_some_and(|source| source.to_lowercase().contains(&query))
                    || row
                        .description
                        .as_ref()
                        .is_some_and(|text| text.to_lowercase().contains(&query))
            })
            .map(|(ix, _)| ix)
            .collect();
    }
}

impl ListDelegate for SkillListDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.query = query.to_string();
        self.apply();
        cx.notify();
        Task::ready(())
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.matches.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let row = self.rows.get(*self.matches.get(ix.row)?)?;
        let skill = &row.skill;
        let status = skill.status.as_deref().unwrap_or("tracked");
        let has_update = self.updates.contains(&skill.name);
        let theme = cx.theme();
        let subtitle: SharedString = row
            .description
            .clone()
            .unwrap_or_else(|| "No description".into());

        Some(
            ListItem::new(SharedString::from(format!("skill-{}", skill.name)))
                .selected(self.selected == Some(ix))
                .py_1p5()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .truncate()
                                        .child(skill.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(subtitle),
                                ),
                        )
                        .when(has_update, |this| {
                            this.child(
                                h_flex()
                                    .flex_shrink_0()
                                    .gap_0p5()
                                    .text_xs()
                                    .text_color(theme.info)
                                    .child(Icon::new(Lucide::CircleArrowUp).xsmall())
                                    .child("Update"),
                            )
                        })
                        .when(status != "tracked", |this| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(if status == "missing" {
                                        theme.danger
                                    } else {
                                        theme.warning
                                    })
                                    .child(status_label(status)),
                            )
                        }),
                ),
        )
    }

    fn loading(&self, _: &App) -> bool {
        self.loading && self.rows.is_empty()
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        let message = if self.rows.is_empty() {
            "No skills installed here."
        } else {
            "No skills match."
        };
        h_flex()
            .size_full()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(message)
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "modified" => "Modified",
        "untracked" => "Untracked",
        "missing" => "Missing",
        _ => "Tracked",
    }
}

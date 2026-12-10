//! The main window: a sidebar of scopes, the installed-skills browser grouped
//! by source repo, and the skills.sh search page. Every change runs through
//! `npx skills`.

mod add_dialog;
mod detail;
mod discover;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, StyledExt as _,
    TitleBar, WindowExt as _,
    button::{Button, ButtonGroup, ButtonVariant, ButtonVariants as _},
    h_flex,
    input::{InputEvent, InputState},
    list::{List, ListEvent, ListState},
    notification::Notification,
    scroll::ScrollableElement as _,
    sidebar::{
        Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu,
        SidebarMenuItem,
    },
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, Subscription, Window,
    div, prelude::FluentBuilder as _, px,
};

use crate::{
    Refresh,
    cli::{
        self, AgentCatalog, CheckReport, InstalledSkill, Run, Scope, SearchHit, SkillPreview,
        SourceSkill,
    },
    config::{Appearance, Config},
    skill_list::{RepoFilter, RepoListDelegate, RepoRow, SkillListDelegate, SkillRow},
};

/// Installed lists older than this are re-read when the window regains focus,
/// so changes made with `npx skills` in a terminal show up on their own.
const STALE_AFTER: Duration = Duration::from_secs(3);
/// Update checks clone every source, so they repeat less often.
const CHECK_STALE_AFTER: Duration = Duration::from_secs(10 * 60);
const MAX_RUNS: usize = 100;

#[derive(Clone, PartialEq)]
enum Page {
    Installed(Scope),
    Discover,
}

#[derive(Clone, PartialEq)]
enum Selection {
    None,
    Skill(String),
    /// A source repo, by its lock-file name such as `owner/repo`.
    Source(String),
}

/// Something fetched in the background.
enum Remote<T> {
    Loading,
    Ready(T),
    Failed(SharedString),
}

#[derive(Default)]
struct CheckState {
    report: Option<CheckReport>,
    checking: bool,
    error: Option<SharedString>,
    checked_at: Option<Instant>,
    generation: u64,
}

#[derive(Default)]
struct ScopeState {
    skills: Vec<InstalledSkill>,
    loading: bool,
    loaded: bool,
    error: Option<SharedString>,
    loaded_at: Option<Instant>,
    generation: u64,
    check: CheckState,
}

impl ScopeState {
    fn updates(&self) -> &[String] {
        self.check
            .report
            .as_ref()
            .map_or(&[], |report| report.updates.as_slice())
    }

    fn has_update(&self, name: &str) -> bool {
        self.updates().iter().any(|n| n == name)
    }

    fn new_count(&self, source: &str) -> usize {
        self.check
            .report
            .as_ref()
            .and_then(|report| report.new_in(source))
            .map_or(0, |new| new.count)
    }
}

#[derive(Clone)]
struct SkillDoc {
    description: Option<SharedString>,
    body: SharedString,
}

#[derive(Default)]
struct SearchState {
    query: String,
    /// The result shown in the details pane, as `owner/repo@skill`.
    selected: Option<String>,
    loading: bool,
    searched: bool,
    hits: Vec<SearchHit>,
    error: Option<SharedString>,
    generation: u64,
}

/// The Add Skill dialog's choices.
#[derive(Default)]
struct AddForm {
    target: usize,
    /// `false`: let the CLI pick agents, exactly as `skills add -y` does.
    choose_agents: bool,
    agents: BTreeSet<String>,
    show_all_agents: bool,
}

pub struct SkillsApp {
    page: Page,
    projects: Vec<PathBuf>,
    scopes: HashMap<Scope, ScopeState>,
    /// SKILL.md contents keyed by skill folder; `None` means there is none.
    docs: HashMap<PathBuf, Option<SkillDoc>>,
    /// Every skill each source repo offers, from `resolveSource()`.
    source_skills: HashMap<String, Remote<Vec<SourceSkill>>>,
    agents: HashMap<Scope, Remote<AgentCatalog>>,
    /// Search results read with `skills use`, keyed by package.
    previews: HashMap<String, Remote<SkillPreview>>,
    appearance: Appearance,
    repos: Entity<ListState<RepoListDelegate>>,
    repo_filter: RepoFilter,
    list: Entity<ListState<SkillListDelegate>>,
    selection: Selection,
    /// The label of the change that is running, if any. One at a time.
    busy: Option<SharedString>,
    runs: Vec<Run>,
    search_input: Entity<InputState>,
    search: SearchState,
    add_input: Entity<InputState>,
    add: AddForm,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SkillsApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let repos = cx.new(|cx| ListState::new(RepoListDelegate::default(), window, cx));
        let list =
            cx.new(|cx| ListState::new(SkillListDelegate::default(), window, cx).searchable(true));
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search skills.sh, e.g. react, testing, pdf")
        });
        let add_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("owner/repo or owner/repo@skill"));

        let subscriptions = vec![
            cx.subscribe_in(
                &repos,
                window,
                |this, repos, event: &ListEvent, window, cx| {
                    if let ListEvent::Select(ix) | ListEvent::Confirm(ix) = event {
                        let filter = repos.read(cx).delegate().filter_at(*ix).cloned();
                        if let Some(filter) = filter {
                            this.select_repo(filter, window, cx);
                        }
                    }
                },
            ),
            cx.subscribe_in(
                &list,
                window,
                |this, list, event: &ListEvent, window, cx| {
                    if let ListEvent::Select(ix) | ListEvent::Confirm(ix) = event {
                        let name = list
                            .read(cx)
                            .delegate()
                            .skill_at(*ix)
                            .map(|s| s.name.clone());
                        if let Some(name) = name {
                            this.selection = Selection::Skill(name);
                            this.sync_list(window, cx);
                            cx.notify();
                        }
                    }
                },
            ),
            cx.subscribe_in(
                &search_input,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.run_search(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &add_input,
                window,
                |_, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => window.dispatch_action(
                        Box::new(gpui_kit::base::actions::Confirm { secondary: false }),
                        cx,
                    ),
                    // Redraw the command preview as the package changes.
                    InputEvent::Change => window.refresh(),
                    _ => {}
                },
            ),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.appearance == Appearance::Auto {
                    Appearance::Auto.apply(Some(window), cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.refresh_if_stale(window, cx);
                }
            }),
        ];

        let config = Config::load();
        let mut app = Self {
            page: Page::Installed(Scope::Global),
            projects: config.projects,
            scopes: HashMap::new(),
            docs: HashMap::new(),
            source_skills: HashMap::new(),
            agents: HashMap::new(),
            previews: HashMap::new(),
            appearance: config.appearance,
            repos,
            repo_filter: RepoFilter::All,
            list,
            selection: Selection::None,
            busy: None,
            runs: Vec::new(),
            search_input,
            search: SearchState::default(),
            add_input,
            add: AddForm::default(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        app.refresh(Scope::Global, window, cx);
        app
    }

    // ---- Readers for tests ------------------------------------------------

    /// Names of the skills listed for the page on screen, as the CLI reported them.
    #[doc(hidden)]
    pub fn visible_skill_names(&self) -> Vec<String> {
        self.current_state()
            .map(|state| state.skills.iter().map(|s| s.name.clone()).collect())
            .unwrap_or_default()
    }

    #[doc(hidden)]
    pub fn selected_skill_name(&self) -> Option<&str> {
        match &self.selection {
            Selection::Skill(name) => Some(name),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn selected_source(&self) -> Option<&str> {
        match &self.selection {
            Selection::Source(source) => Some(source),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn check_report(&self) -> Option<&CheckReport> {
        self.current_state()?.check.report.as_ref()
    }

    #[doc(hidden)]
    pub fn available_from(&self, source: &str) -> Option<Vec<String>> {
        match self.source_skills.get(source)? {
            Remote::Ready(_) => Some(
                self.not_installed(source)
                    .into_iter()
                    .map(|s| s.name)
                    .collect(),
            ),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn search_results(&self) -> Vec<String> {
        self.search
            .hits
            .iter()
            .map(|hit| hit.package.clone())
            .collect()
    }

    #[doc(hidden)]
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    #[doc(hidden)]
    pub fn is_checking(&self) -> bool {
        self.current_state().is_some_and(|s| s.check.checking)
    }

    // ---- Data -----------------------------------------------------------

    fn current_scope(&self) -> Option<&Scope> {
        match &self.page {
            Page::Installed(scope) => Some(scope),
            Page::Discover => None,
        }
    }

    fn current_state(&self) -> Option<&ScopeState> {
        self.current_scope()
            .and_then(|scope| self.scopes.get(scope))
    }

    fn selected_skill(&self) -> Option<&InstalledSkill> {
        let Selection::Skill(name) = &self.selection else {
            return None;
        };
        self.current_state()?
            .skills
            .iter()
            .find(|s| &s.name == name)
    }

    /// Skills a source offers that aren't installed in the current scope.
    fn not_installed(&self, source: &str) -> Vec<SourceSkill> {
        let Some(Remote::Ready(offered)) = self.source_skills.get(source) else {
            return Vec::new();
        };
        let installed: HashSet<&str> = self
            .current_state()
            .map(|state| {
                state
                    .skills
                    .iter()
                    .flat_map(|s| [Some(s.name.as_str()), s.renamed_from.as_deref()])
                    .flatten()
                    .collect()
            })
            .unwrap_or_default();
        offered
            .iter()
            .filter(|skill| !installed.contains(skill.name.as_str()))
            .cloned()
            .collect()
    }

    /// Re-read the installed list for `scope` with `npx skills ls --json`.
    fn refresh(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.scopes.entry(scope.clone()).or_default();
        state.loading = true;
        state.generation += 1;
        let generation = state.generation;
        self.sync_list(window, cx);
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let job_scope = scope.clone();
            let result = cx
                .background_spawn(async move { cli::list(&job_scope) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let state = this.scopes.entry(scope.clone()).or_default();
                if state.generation != generation {
                    return;
                }
                state.loading = false;
                state.loaded = true;
                state.loaded_at = Some(Instant::now());
                match result {
                    Ok((skills, run)) => {
                        state.skills = skills;
                        state.error = None;
                        this.push_run(run);
                    }
                    Err(err) => {
                        state.error = Some(err.message.clone().into());
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                    }
                }
                this.load_docs(&scope, window, cx);
                this.check_if_stale(scope.clone(), window, cx);
                this.sync_list(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_if_stale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scope) = self.current_scope().cloned() else {
            return;
        };
        let stale = self.scopes.get(&scope).is_none_or(|state| {
            !state.loading && state.loaded_at.is_none_or(|at| at.elapsed() > STALE_AFTER)
        });
        if stale && self.busy.is_none() {
            self.refresh(scope, window, cx);
        }
    }

    fn check_if_stale(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.scopes.get(&scope) else {
            return;
        };
        let has_tracked = state
            .skills
            .iter()
            .any(|s| s.status.as_deref() != Some("untracked"));
        let stale = state
            .check
            .checked_at
            .is_none_or(|at| at.elapsed() > CHECK_STALE_AFTER);
        if has_tracked && stale && !state.check.checking {
            self.run_check(scope, window, cx);
        }
    }

    /// `npx skills check`, read into updates and new skills per source.
    fn run_check(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let check = &mut self.scopes.entry(scope.clone()).or_default().check;
        check.checking = true;
        check.generation += 1;
        let generation = check.generation;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let job_scope = scope.clone();
            let result = cx
                .background_spawn(async move { cli::check(&job_scope) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let check = &mut this.scopes.entry(scope.clone()).or_default().check;
                if check.generation != generation {
                    return;
                }
                check.checking = false;
                check.checked_at = Some(Instant::now());
                match result {
                    Ok((report, run)) => {
                        check.report = Some(report);
                        check.error = None;
                        this.push_run(run);
                    }
                    Err(err) => {
                        check.error = Some(err.message.clone().into());
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                    }
                }
                this.sync_list(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read SKILL.md for any listed skill not read yet, off the main thread.
    fn load_docs(&mut self, scope: &Scope, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.scopes.get(scope) else {
            return;
        };
        let paths: Vec<PathBuf> = state.skills.iter().map(|s| s.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let docs = cx
                .background_spawn(async move {
                    paths
                        .into_iter()
                        .map(|path| {
                            let doc = cli::read_skill_doc(&path).map(|doc| SkillDoc {
                                description: doc.description.map(Into::into),
                                body: doc.body.into(),
                            });
                            (path, doc)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.docs.extend(docs);
                this.sync_list(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Fetch every skill a source offers, once per session.
    fn load_source_skills(&mut self, source: String, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.source_skills.get(&source),
            Some(Remote::Loading | Remote::Ready(_))
        ) {
            return;
        }
        self.source_skills.insert(source.clone(), Remote::Loading);
        cx.spawn_in(window, async move |this, cx| {
            let job_source = source.clone();
            let result = cx
                .background_spawn(async move { cli::source_skills(&job_source) })
                .await;
            this.update(cx, |this, cx| {
                let entry = match result {
                    Ok((skills, run)) => {
                        this.push_run(run);
                        Remote::Ready(skills)
                    }
                    Err(err) => {
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                        Remote::Failed(err.message.into())
                    }
                };
                this.source_skills.insert(source, entry);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Agents for the Add Skill dialog, from the `skills` package.
    fn load_agents(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.agents.get(&scope),
            Some(Remote::Loading | Remote::Ready(_))
        ) {
            return;
        }
        self.agents.insert(scope.clone(), Remote::Loading);
        cx.spawn_in(window, async move |this, cx| {
            let job_scope = scope.clone();
            let result = cx
                .background_spawn(async move { cli::agents(&job_scope) })
                .await;
            this.update(cx, |this, cx| {
                let entry = match result {
                    Ok((catalog, run)) => {
                        this.push_run(run);
                        Remote::Ready(catalog)
                    }
                    Err(err) => {
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                        Remote::Failed(err.message.into())
                    }
                };
                this.agents.insert(scope, entry);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Push the current scope's repos, skills and check results into the
    /// two columns, keeping their selections.
    fn sync_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.current_state();
        let skills: &[InstalledSkill] = state.map_or(&[], |s| s.skills.as_slice());
        let rows: Vec<SkillRow> = skills
            .iter()
            .map(|skill| SkillRow {
                skill: skill.clone(),
                description: self
                    .docs
                    .get(&skill.path)
                    .and_then(|doc| doc.as_ref())
                    .and_then(|doc| doc.description.clone()),
            })
            .collect();
        let loading = state.is_none_or(|s| s.loading);
        let updates: HashSet<String> = skills
            .iter()
            .filter(|skill| state.is_some_and(|s| s.has_update(&skill.name)))
            .map(|skill| skill.name.clone())
            .collect();

        // All skills, then each repo alphabetically, then hand-added skills.
        let mut sources: Vec<&str> = skills.iter().filter_map(|s| s.source.as_deref()).collect();
        sources.sort_by_cached_key(|source| source.to_lowercase());
        sources.dedup();
        let repo_row = |filter: RepoFilter| {
            let members: Vec<&InstalledSkill> = skills
                .iter()
                .filter(|skill| match &filter {
                    RepoFilter::All => true,
                    other => &RepoFilter::for_skill(skill) == other,
                })
                .collect();
            RepoRow {
                updates: members.iter().filter(|s| updates.contains(&s.name)).count(),
                new_skills: match &filter {
                    RepoFilter::Source(source) => state.map_or(0, |s| s.new_count(source)),
                    RepoFilter::All => state
                        .and_then(|s| s.check.report.as_ref())
                        .map_or(0, |r| r.new_skills.iter().map(|n| n.count).sum()),
                    RepoFilter::Local => 0,
                },
                skills: members.len(),
                filter,
            }
        };
        let mut repo_rows = vec![repo_row(RepoFilter::All)];
        repo_rows.extend(
            sources
                .iter()
                .map(|source| repo_row(RepoFilter::Source(source.to_string()))),
        );
        if skills.iter().any(|s| s.source.is_none()) {
            repo_rows.push(repo_row(RepoFilter::Local));
        }

        // A repo whose last skill was removed falls back to All skills.
        if !loading && !repo_rows.iter().any(|row| row.filter == self.repo_filter) {
            self.repo_filter = RepoFilter::All;
            if matches!(self.selection, Selection::Source(_)) {
                self.selection = Selection::None;
            }
        }

        let filter = self.repo_filter.clone();
        self.repos.update(cx, |list, cx| {
            list.delegate_mut().set_rows(repo_rows);
            let ix = list.delegate().position_of(&filter);
            list.set_selected_index(ix, window, cx);
            cx.notify();
        });
        let selected_name = match &self.selection {
            Selection::Skill(name) => Some(name.clone()),
            _ => None,
        };
        self.list.update(cx, |list, cx| {
            list.delegate_mut().set_rows(rows, filter, updates);
            list.delegate_mut().set_loading(loading);
            let ix = selected_name.and_then(|name| list.delegate().position_of(&name));
            list.set_selected_index(ix, window, cx);
            cx.notify();
        });
    }

    fn push_run(&mut self, run: Run) {
        self.runs.push(run);
        if self.runs.len() > MAX_RUNS {
            self.runs.remove(0);
        }
    }

    // ---- Navigation -----------------------------------------------------

    fn open_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.selection = Selection::None;
        self.repo_filter = RepoFilter::All;
        self.sync_list(window, cx);
        match &self.page {
            Page::Installed(scope) => {
                let scope = scope.clone();
                if self
                    .scopes
                    .get(&scope)
                    .is_none_or(|s| !s.loaded && !s.loading)
                {
                    self.refresh(scope, window, cx);
                } else {
                    self.refresh_if_stale(window, cx);
                }
            }
            Page::Discover => {
                self.search_input
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        }
        cx.notify();
    }

    fn open_source(&mut self, source: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select_repo(RepoFilter::Source(source), window, cx);
    }

    /// Show one repo's skills in the skills column and the repo itself in
    /// the detail pane.
    fn select_repo(&mut self, filter: RepoFilter, window: &mut Window, cx: &mut Context<Self>) {
        self.repo_filter = filter.clone();
        self.selection = match filter {
            RepoFilter::Source(source) => {
                self.load_source_skills(source.clone(), window, cx);
                Selection::Source(source)
            }
            _ => Selection::None,
        };
        self.sync_list(window, cx);
        cx.notify();
    }

    fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add Project".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if !this.projects.contains(&path) {
                    this.projects.push(path.clone());
                    this.save_config(window, cx);
                }
                this.open_page(Page::Installed(Scope::Project(path)), window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn remove_project(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.retain(|p| p != &path);
        self.scopes.remove(&Scope::Project(path.clone()));
        self.save_config(window, cx);
        if self.page == Page::Installed(Scope::Project(path)) {
            self.open_page(Page::Installed(Scope::Global), window, cx);
        }
        cx.notify();
    }

    fn save_config(&self, window: &mut Window, cx: &mut Context<Self>) {
        let config = Config {
            projects: self.projects.clone(),
            appearance: self.appearance,
        };
        if let Err(err) = config.save() {
            window.push_notification(
                Notification::error(format!("Couldn’t save your settings: {err}")),
                cx,
            );
        }
    }

    fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.appearance = appearance;
        appearance.apply(Some(window), cx);
        self.save_config(window, cx);
        cx.notify();
    }

    #[doc(hidden)]
    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    #[doc(hidden)]
    pub fn selected_hit(&self) -> Option<&str> {
        self.search.selected.as_deref()
    }

    #[doc(hidden)]
    pub fn has_preview(&self, package: &str) -> bool {
        matches!(self.previews.get(package), Some(Remote::Ready(_)))
    }

    // ---- Changes through the CLI ----------------------------------------

    /// Run one change (add, remove, update), then re-read the list and
    /// re-check for updates.
    fn run_change(
        &mut self,
        label: impl Into<SharedString>,
        scope: Scope,
        done: impl Into<SharedString>,
        job: impl FnOnce() -> cli::CliResult<()> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(label.into());
        let done = done.into();
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async move { job() }).await;
            this.update_in(cx, |this, window, cx| {
                this.busy = None;
                match result {
                    Ok(((), run)) => {
                        this.push_run(run);
                        window.push_notification(Notification::success(done), cx);
                    }
                    Err(err) => {
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                        window.push_notification(
                            Notification::error(err.message).title("The command failed"),
                            cx,
                        );
                    }
                }
                this.refresh(scope.clone(), window, cx);
                this.run_check(scope.clone(), window, cx);
                if let Page::Installed(current) = &this.page
                    && current != &scope
                {
                    let current = current.clone();
                    this.refresh(current, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn update_skills(
        &mut self,
        scope: Scope,
        names: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (label, done) = match names.as_slice() {
            [] => (
                "Updating skills…".to_string(),
                "Skills are up to date".to_string(),
            ),
            [name] => (format!("Updating {name}…"), format!("Updated {name}")),
            _ => (
                format!("Updating {} skills…", names.len()),
                format!("Updated {} skills", names.len()),
            ),
        };
        let job_scope = scope.clone();
        self.run_change(
            label,
            scope,
            done,
            move || cli::update(&job_scope, &names),
            window,
            cx,
        );
    }

    fn install_new_from_source(
        &mut self,
        scope: Scope,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let job_scope = scope.clone();
        let job_source = source.clone();
        self.run_change(
            format!("Installing new skills from {source}…"),
            scope,
            format!("Installed new skills from {source}"),
            move || cli::install_new_from_source(&job_scope, &job_source),
            window,
            cx,
        );
    }

    fn confirm_remove(
        &mut self,
        skill: InstalledSkill,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(scope) = self.current_scope().cloned() else {
            return;
        };
        let this = cx.entity();
        let mut args = vec!["remove", skill.name.as_str(), "-y"];
        if scope == Scope::Global {
            args.push("-g");
        }
        let command = cli::display_command(&args);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            let scope = scope.clone();
            let name = skill.name.clone();
            alert
                .title(format!("Remove “{}”?", skill.name))
                .description(format!(
                    "Deletes its files and unlinks it from {}. Runs {command}.",
                    agents_phrase(&skill.agents)
                ))
                .confirm()
                .ok_text("Remove")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    let scope = scope.clone();
                    let name = name.clone();
                    this.update(cx, |this, cx| {
                        let job_scope = scope.clone();
                        let job_name = name.clone();
                        this.run_change(
                            format!("Removing {name}…"),
                            scope,
                            format!("Removed {name}"),
                            move || cli::remove(&job_scope, &[job_name]),
                            window,
                            cx,
                        );
                    });
                    true
                })
        });
    }

    fn open_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.open_sheet(cx, move |sheet, _, cx| {
            let runs = this.read(cx).runs.clone();
            sheet.title("Activity").size(px(620.)).child(
                v_flex()
                    .gap_4()
                    .when(runs.is_empty(), |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("Commands the app runs appear here."),
                        )
                    })
                    .children(runs.iter().enumerate().rev().map(|(ix, run)| {
                        v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Icon::new(if run.success {
                                            Lucide::CircleCheck
                                        } else {
                                            Lucide::CircleX
                                        })
                                        .small()
                                        .text_color(
                                            if run.success {
                                                cx.theme().success
                                            } else {
                                                cx.theme().danger
                                            },
                                        ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .child(run.command.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format_duration(run.duration)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("in {}", tilde(&run.cwd))),
                            )
                            .child(output_block(
                                SharedString::from(format!("run-{ix}")),
                                run.output().trim().to_string().into(),
                                cx,
                            ))
                    })),
            )
        });
    }

    // ---- Rendering ------------------------------------------------------

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let nav = move |page: Page| {
            let this = this.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                let page = page.clone();
                this.update(cx, |this, cx| this.open_page(page, window, cx))
                    .ok();
            }
        };

        let global = Page::Installed(Scope::Global);
        let mut installed = SidebarMenu::new().child(
            SidebarMenuItem::new("Global")
                .id("nav-global")
                .icon(Lucide::Globe)
                .active(self.page == global)
                .suffix({
                    let count = self.count_label(&Scope::Global);
                    move |_, _| count.clone()
                })
                .on_click(nav(global.clone())),
        );
        for path in &self.projects {
            let scope = Scope::Project(path.clone());
            let page = Page::Installed(scope.clone());
            let remove = {
                let this = cx.entity().downgrade();
                let path = path.clone();
                move |menu: gpui_kit::component::menu::PopupMenu,
                      _: &mut Window,
                      _: &mut gpui_kit::App| {
                    let this = this.clone();
                    let path = path.clone();
                    menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new("Remove from Sidebar")
                            .on_click(move |_, window, cx| {
                                let path = path.clone();
                                this.update(cx, |this, cx| this.remove_project(path, window, cx))
                                    .ok();
                            }),
                    )
                }
            };
            installed = installed.child(
                SidebarMenuItem::new(scope.label())
                    .id(SharedString::from(format!("project-{}", path.display())))
                    .icon(Lucide::Folder)
                    .active(self.page == page)
                    .suffix({
                        let count = self.count_label(&scope);
                        move |_, _| count.clone()
                    })
                    .context_menu(remove)
                    .on_click(nav(page)),
            );
        }
        installed = installed.child(
            SidebarMenuItem::new("Add Project…")
                .id("nav-add-project")
                .icon(Lucide::FolderPlus)
                .on_click({
                    let this = cx.entity().downgrade();
                    move |_, window, cx| {
                        this.update(cx, |this, cx| this.add_project(window, cx))
                            .ok();
                    }
                }),
        );

        Sidebar::new("nav")
            .collapsible(SidebarCollapsible::None)
            .w(px(230.))
            .header(
                SidebarHeader::new().child(
                    v_flex()
                        .child(div().text_sm().font_semibold().child("Skills"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Managed with npx skills"),
                        ),
                ),
            )
            .footer(SidebarFooter::new().child(self.render_appearance_switch(cx)))
            .child(SidebarGroup::new("Installed").child(installed))
            .child(
                SidebarGroup::new("Discover").child(
                    SidebarMenu::new().child(
                        SidebarMenuItem::new("Search skills.sh")
                            .id("nav-discover")
                            .icon(Lucide::Search)
                            .active(self.page == Page::Discover)
                            .on_click(nav(Page::Discover)),
                    ),
                ),
            )
    }

    fn render_appearance_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Appearance"),
            )
            .child(
                ButtonGroup::new("appearance")
                    .xsmall()
                    .outline()
                    .children(Appearance::ALL.map(|appearance| {
                        let (id, icon, tip) = match appearance {
                            Appearance::Light => ("appearance-light", Lucide::Sun, "Light"),
                            Appearance::Dark => ("appearance-dark", Lucide::Moon, "Dark"),
                            Appearance::Auto => {
                                ("appearance-auto", Lucide::Monitor, "Match system")
                            }
                        };
                        Button::new(id)
                            .icon(icon)
                            .tooltip(tip)
                            .selected(self.appearance == appearance)
                    }))
                    .on_click(cx.listener(|this, picked: &Vec<usize>, window, cx| {
                        if let Some(&ix) = picked.first() {
                            this.set_appearance(Appearance::ALL[ix], window, cx);
                        }
                    })),
            )
    }

    fn count_label(&self, scope: &Scope) -> SharedString {
        self.scopes
            .get(scope)
            .filter(|state| state.loaded)
            .map(|state| state.skills.len().to_string())
            .unwrap_or_default()
            .into()
    }

    /// One line under the scope title: what the last check found.
    fn check_summary(&self, state: Option<&ScopeState>) -> Option<(SharedString, bool)> {
        let check = &state?.check;
        if check.checking {
            return Some(("Checking for updates…".into(), false));
        }
        if let Some(error) = &check.error {
            return Some((format!("Couldn’t check for updates: {error}").into(), false));
        }
        let report = check.report.as_ref()?;
        let mut parts = Vec::new();
        match report.updates.len() {
            0 => {}
            1 => parts.push("1 update".to_string()),
            n => parts.push(format!("{n} updates")),
        }
        let new: usize = report.new_skills.iter().map(|n| n.count).sum();
        if new > 0 {
            let repos = report.new_skills.len();
            parts.push(format!(
                "{new} new {} in {repos} {}",
                if new == 1 { "skill" } else { "skills" },
                if repos == 1 { "repo" } else { "repos" }
            ));
        }
        if !report.modified.is_empty() {
            parts.push(format!("{} with local changes", report.modified.len()));
        }
        let attention = !parts.is_empty();
        if parts.is_empty() {
            parts.push("Everything is up to date".into());
        }
        Some((parts.join(" · ").into(), attention))
    }

    fn render_installed(&self, scope: &Scope, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.scopes.get(scope);
        let loading = state.is_some_and(|s| s.loading);
        let checking = state.is_some_and(|s| s.check.checking);
        let busy = self.busy.is_some();
        let has_tracked = state.is_some_and(|s| {
            s.skills
                .iter()
                .any(|skill| skill.status.as_deref() != Some("untracked"))
        });
        let known_updates: Option<Vec<String>> = state
            .and_then(|s| s.check.report.as_ref())
            .map(|report| report.updates.clone());
        let place = match scope {
            Scope::Global => "Available in every project".to_string(),
            Scope::Project(path) => tilde(path),
        };
        let summary = self.check_summary(state);

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_lg().font_semibold().child(scope.label()))
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(div().truncate().child(place))
                                    .when_some(summary, |this, (summary, attention)| {
                                        this.child("·").child(
                                            div()
                                                .id("check-summary")
                                                .truncate()
                                                .when(attention, |this| {
                                                    this.text_color(cx.theme().info)
                                                })
                                                .child(summary),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        Button::new("refresh")
                            .ghost()
                            .small()
                            .icon(Lucide::RefreshCw)
                            .loading(loading)
                            .tooltip("Reload (⌘R)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(scope) = this.current_scope().cloned() {
                                    this.refresh(scope, window, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("check")
                            .outline()
                            .small()
                            .label("Check for Updates")
                            .loading(checking)
                            .disabled(checking || !has_tracked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(scope) = this.current_scope().cloned() {
                                    this.run_check(scope, window, cx);
                                }
                            })),
                    )
                    .child({
                        let count = known_updates.as_ref().map(Vec::len);
                        Button::new("update-all")
                            .small()
                            .map(|this| {
                                if count.is_some_and(|n| n > 0) {
                                    this.primary()
                                } else {
                                    this.outline()
                                }
                            })
                            .label(match count {
                                Some(n) if n > 0 => format!("Update {n}"),
                                _ => "Update All".to_string(),
                            })
                            .disabled(busy || !has_tracked || count == Some(0))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(scope) = this.current_scope().cloned() {
                                    // Name the known updates; with none known, update all.
                                    let names = this
                                        .current_state()
                                        .map(|s| s.updates().to_vec())
                                        .unwrap_or_default();
                                    this.update_skills(scope, names, window, cx);
                                }
                            }))
                    })
                    .child(
                        Button::new("add")
                            .small()
                            .outline()
                            .icon(Lucide::Plus)
                            .label("Add Skill")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_dialog(None, window, cx)
                            })),
                    ),
            )
            .when_some(state.and_then(|s| s.error.clone()), |this, error| {
                this.child(
                    h_flex()
                        .px_4()
                        .py_2()
                        .gap_2()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(Icon::new(Lucide::CircleX).small())
                        .child(div().flex_1().min_w_0().child(error)),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        div()
                            .w(px(240.))
                            .flex_shrink_0()
                            .h_full()
                            .border_r_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().sidebar.opacity(0.5))
                            .child(List::new(&self.repos)),
                    )
                    .child(
                        div()
                            .w(px(300.))
                            .flex_shrink_0()
                            .h_full()
                            .border_r_1()
                            .border_color(cx.theme().border)
                            .child(List::new(&self.list).search_placeholder(
                                match &self.repo_filter {
                                    RepoFilter::Source(source) => format!("Filter {source}"),
                                    _ => "Filter skills".to_string(),
                                },
                            )),
                    )
                    .child(match &self.selection {
                        Selection::Source(source) => {
                            self.render_source(source, cx).into_any_element()
                        }
                        _ => self.render_skill(cx).into_any_element(),
                    }),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let last = self.runs.last();
        h_flex()
            .h(px(30.))
            .px_3()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .map(|this| match (&self.busy, last) {
                (Some(label), _) => this
                    .child(Spinner::new().xsmall())
                    .child(div().flex_1().child(label.clone())),
                (None, Some(run)) => this
                    .child(
                        Icon::new(if run.success {
                            Lucide::Check
                        } else {
                            Lucide::X
                        })
                        .xsmall()
                        .text_color(if run.success {
                            cx.theme().muted_foreground
                        } else {
                            cx.theme().danger
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(run.command.clone()),
                    )
                    .child(format_duration(run.duration)),
                (None, None) => this.child(div().flex_1().child("Ready")),
            })
            .child(
                Button::new("activity")
                    .ghost()
                    .xsmall()
                    .icon(Lucide::ScrollText)
                    .label("Activity")
                    .on_click(cx.listener(|this, _, window, cx| this.open_activity(window, cx))),
            )
    }
}

impl Focusable for SkillsApp {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SkillsApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.page {
            Page::Installed(scope) => self.render_installed(&scope.clone(), cx).into_any_element(),
            Page::Discover => self.render_discover(cx).into_any_element(),
        };

        v_flex()
            .id("skills-app")
            .key_context("SkillsApp")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Refresh, window, cx| {
                match this.current_scope().cloned() {
                    Some(scope) => this.refresh(scope, window, cx),
                    None => this.run_search(cx),
                }
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().child(
                    div()
                        .flex_1()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Skills"),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.render_sidebar(cx))
                    .child(content),
            )
            .child(self.render_status_bar(cx))
    }
}

// ---- Helpers --------------------------------------------------------------

fn agents_phrase(agents: &[String]) -> String {
    match agents.len() {
        0 => "its agents".to_string(),
        1 => agents[0].clone(),
        n => format!("{n} agents"),
    }
}

fn tilde(path: &Path) -> String {
    let home = cli::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn format_duration(duration: Duration) -> String {
    if duration.as_secs_f32() < 1.0 {
        format!("{} ms", duration.as_millis())
    } else {
        format!("{:.1} s", duration.as_secs_f32())
    }
}

fn command_line(id: &'static str, command: String, cx: &gpui_kit::App) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .bg(cx.theme().muted)
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(cx.theme().muted_foreground)
        .child(command)
}

fn output_block(
    id: impl Into<SharedString>,
    output: SharedString,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    let text: SharedString = if output.is_empty() {
        "(no output)".into()
    } else {
        output
    };
    div()
        .id(gpui_kit::ElementId::Name(id.into()))
        .max_h(px(360.))
        .overflow_y_scrollbar()
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .bg(cx.theme().muted)
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .whitespace_normal()
        .child(text)
}

fn centered_note(content: impl IntoElement, cx: &gpui_kit::App) -> impl IntoElement {
    h_flex()
        .w_full()
        .py_16()
        .justify_center()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(content)
}

fn section_heading(text: impl Into<SharedString>, cx: &gpui_kit::App) -> impl IntoElement {
    div()
        .text_xs()
        .font_semibold()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

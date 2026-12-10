//! The Add Skill dialog: package, destination and agents.

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::{DialogAction, DialogClose, DialogFooter},
    h_flex,
    input::Input,
    radio::RadioGroup,
    scroll::ScrollableElement as _,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    App, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use super::{Remote, SkillsApp, command_line, tilde};
use crate::cli::{self, AgentCatalog, AgentInfo, Scope};

impl SkillsApp {
    /// Places a skill can be installed: global first, then each project.
    pub(super) fn targets(&self) -> Vec<Scope> {
        std::iter::once(Scope::Global)
            .chain(self.projects.iter().cloned().map(Scope::Project))
            .collect()
    }

    fn add_target_scope(&self) -> Scope {
        self.targets()
            .get(self.add.target)
            .cloned()
            .unwrap_or(Scope::Global)
    }

    /// Agents the CLI can install into for `scope`: global installs need an
    /// agent with a global skills folder.
    fn eligible_agents<'a>(catalog: &'a AgentCatalog, scope: &Scope) -> Vec<&'a AgentInfo> {
        catalog
            .supported
            .iter()
            .filter(|agent| *scope != Scope::Global || agent.global_skills_dir.is_some())
            .collect()
    }

    fn reset_agent_choice(&mut self) {
        self.add.choose_agents = false;
        self.add.show_all_agents = false;
        self.add.agents.clear();
    }

    /// `--agent` values for the install: none means the CLI's own default.
    fn chosen_agents(&self) -> Vec<String> {
        if self.add.choose_agents {
            self.add.agents.iter().cloned().collect()
        } else {
            Vec::new()
        }
    }

    pub(super) fn open_add_dialog(
        &mut self,
        package: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let package = package.unwrap_or_default();
        self.add_input
            .update(cx, |input, cx| input.set_value(package, window, cx));
        let current = self.current_scope().cloned().unwrap_or(Scope::Global);
        self.add.target = self
            .targets()
            .iter()
            .position(|scope| scope == &current)
            .unwrap_or(0);
        self.reset_agent_choice();
        self.load_agents(self.add_target_scope(), window, cx);

        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let app = this.read(cx);
            let target = app.add_target_scope();
            let package = app.add_input.read(cx).value().trim().to_string();
            let agents = app.chosen_agents();
            let preview = cli::display_command(&cli::add_args(
                &target,
                if package.is_empty() {
                    "<package>"
                } else {
                    &package
                },
                &[],
                &agents,
            ));
            let can_install =
                !package.is_empty() && !(app.add.choose_agents && app.add.agents.is_empty());
            let on_ok = {
                let this = this.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| this.install_from_dialog(window, cx))
                }
            };

            dialog
                .title("Add Skill")
                .w(px(560.))
                .child(
                    v_flex()
                        .gap_4()
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(field_label("Package"))
                                .child(Input::new(&app.add_input).id("add-package"))
                                .child(hint(
                                    "A GitHub repo, owner/repo@skill, a Git URL, or a local folder.",
                                    cx,
                                )),
                        )
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(field_label("Install to"))
                                .child(
                                    RadioGroup::new("add-target")
                                        .children(app.targets().iter().map(target_label))
                                        .selected_index(Some(app.add.target))
                                        .on_change({
                                            let this = this.clone();
                                            move |ix: &usize, window: &mut Window, cx: &mut App| {
                                                this.update(cx, |this, cx| {
                                                    this.add.target = *ix;
                                                    this.reset_agent_choice();
                                                    let scope = this.add_target_scope();
                                                    this.load_agents(scope, window, cx);
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                ),
                        )
                        .child(app.render_agent_picker(&this, &target, cx))
                        .child(command_line("add-preview", preview, cx)),
                )
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("cancel-add").label("Cancel").outline()),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("install")
                                    .label("Install")
                                    .primary()
                                    .disabled(!can_install),
                            ),
                        ),
                )
                .on_ok(on_ok)
        });
    }

    fn render_agent_picker(
        &self,
        this: &Entity<Self>,
        target: &Scope,
        cx: &App,
    ) -> impl IntoElement {
        let catalog = match self.agents.get(target) {
            Some(Remote::Ready(catalog)) => catalog,
            Some(Remote::Failed(error)) => {
                return v_flex()
                    .gap_1p5()
                    .child(field_label("Agents"))
                    .child(hint(
                        format!("Couldn’t list agents ({error}). The CLI will pick them."),
                        cx,
                    ))
                    .into_any_element();
            }
            _ => {
                return v_flex()
                    .gap_1p5()
                    .child(field_label("Agents"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Spinner::new().small())
                            .child(hint("Finding agents on this Mac…", cx)),
                    )
                    .into_any_element();
            }
        };

        let eligible = Self::eligible_agents(catalog, target);
        let name_of = |id: &str| {
            catalog
                .supported
                .iter()
                .find(|a| a.id == id)
                .map_or(id.to_string(), |a| a.name.clone())
        };
        let detected: Vec<&AgentInfo> = eligible
            .iter()
            .copied()
            .filter(|agent| catalog.detected.contains(&agent.id))
            .collect();
        let detected_names: Vec<String> = catalog.detected.iter().map(|id| name_of(id)).collect();
        let shown: Vec<&AgentInfo> = if self.add.show_all_agents {
            eligible.clone()
        } else {
            detected.clone()
        };

        let on_mode = {
            let this = this.clone();
            let defaults: Vec<String> = detected.iter().map(|a| a.id.clone()).collect();
            move |ix: &usize, _: &mut Window, cx: &mut App| {
                let defaults = defaults.clone();
                this.update(cx, |this, cx| {
                    this.add.choose_agents = *ix == 1;
                    if this.add.choose_agents && this.add.agents.is_empty() {
                        this.add.agents = defaults.into_iter().collect();
                    }
                    cx.notify();
                });
            }
        };

        v_flex()
            .gap_1p5()
            .child(field_label("Agents"))
            .child(
                RadioGroup::new("agent-mode")
                    .children([
                        "Default: the agents npx skills add -y picks",
                        "Choose agents",
                    ])
                    .selected_index(Some(usize::from(self.add.choose_agents)))
                    .on_change(on_mode),
            )
            .when(!self.add.choose_agents, |this| {
                this.child(hint(
                    if detected_names.is_empty() {
                        "No agents detected; the CLI will offer every agent.".to_string()
                    } else {
                        format!(
                            "Detected here: {}, plus agents that share ~/.agents/skills.",
                            detected_names.join(", ")
                        )
                    },
                    cx,
                ))
            })
            .when(self.add.choose_agents, |el| {
                let all_count = eligible.len();
                el.child(
                    div()
                        .id("agent-grid")
                        .max_h(px(200.))
                        .overflow_y_scrollbar()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .p_2()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap_y_1p5()
                                .children(shown.into_iter().map(|agent| {
                                    let id = agent.id.clone();
                                    let checked = self.add.agents.contains(&id);
                                    let this = this.clone();
                                    div().w(px(170.)).child(
                                        Checkbox::new(SharedString::from(format!("agent-{id}")))
                                            .label(agent.name.clone())
                                            .small()
                                            .checked(checked)
                                            .on_change(move |value: &bool, _, cx| {
                                                let id = id.clone();
                                                let value = *value;
                                                this.update(cx, |this, cx| {
                                                    if value {
                                                        this.add.agents.insert(id);
                                                    } else {
                                                        this.add.agents.remove(&id);
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("toggle-all-agents")
                                .xsmall()
                                .ghost()
                                .label(if self.add.show_all_agents {
                                    "Show detected only".to_string()
                                } else {
                                    format!("Show all {all_count} agents")
                                })
                                .on_click({
                                    let this = this.clone();
                                    move |_, _, cx| {
                                        this.update(cx, |this, cx| {
                                            this.add.show_all_agents = !this.add.show_all_agents;
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                        .when(self.add.agents.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .child("Choose at least one agent."),
                            )
                        }),
                )
            })
            .into_any_element()
    }

    /// Returns whether the dialog should close.
    fn install_from_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let package = self.add_input.read(cx).value().trim().to_string();
        let agents = self.chosen_agents();
        if package.is_empty()
            || self.busy.is_some()
            || (self.add.choose_agents && agents.is_empty())
        {
            return false;
        }
        let scope = self.add_target_scope();
        let job_scope = scope.clone();
        let job_package = package.clone();
        self.run_change(
            format!("Installing {package}…"),
            scope.clone(),
            format!("Installed {package} to {}", scope.label()),
            move || cli::add(&job_scope, &job_package, &[], &agents),
            window,
            cx,
        );
        true
    }
}

fn target_label(scope: &Scope) -> SharedString {
    match scope {
        Scope::Global => "Global (all projects)".into(),
        Scope::Project(path) => format!("{}  —  {}", scope.label(), tilde(path)).into(),
    }
}

fn field_label(text: &'static str) -> impl IntoElement {
    div().text_sm().font_medium().child(text)
}

fn hint(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

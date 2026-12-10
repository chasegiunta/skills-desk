//! The right-hand pane: one skill, or one source repo.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    description_list::{DescriptionItem, DescriptionList},
    h_flex,
    link::Link,
    scroll::ScrollableElement as _,
    spinner::Spinner,
    tag::Tag,
    text::TextView,
    v_flex,
};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    div, prelude::FluentBuilder as _, px,
};

use super::{Remote, SkillsApp, section_heading, tilde};
use crate::{cli::Scope, skill_list::status_label};

impl SkillsApp {
    pub(super) fn render_skill(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(skill) = self.selected_skill().cloned() else {
            return v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(Icon::new(Lucide::Package).large())
                .child("Select a skill to see its instructions.")
                .into_any_element();
        };

        let doc = self.docs.get(&skill.path).cloned();
        let status = skill.status.clone().unwrap_or_else(|| "tracked".into());
        let busy = self.busy.is_some();
        let scope = self.current_scope().cloned().unwrap_or(Scope::Global);
        let has_update = self
            .current_state()
            .is_some_and(|s| s.has_update(&skill.name));
        let reveal_label = if cfg!(target_os = "macos") {
            "Show in Finder"
        } else {
            "Show in Folder"
        };

        let mut info = DescriptionList::horizontal()
            .columns(1)
            .label_width(px(96.))
            .child(
                DescriptionItem::new("Source").value(match (&skill.source, &skill.source_url) {
                    (Some(source), _) => source.clone(),
                    (None, Some(url)) => url.clone(),
                    _ => "Not tracked by the lock file".into(),
                }),
            )
            .child(DescriptionItem::new("Folder").value(tilde(&skill.path)))
            .child(
                DescriptionItem::new("Agents").value(if skill.agents.is_empty() {
                    "None".to_string()
                } else {
                    skill.agents.join(", ")
                }),
            );
        if let Some(original) = &skill.renamed_from {
            info = info.child(DescriptionItem::new("Renamed from").value(original.clone()));
        }

        let description = doc
            .as_ref()
            .and_then(|doc| doc.as_ref())
            .and_then(|doc| doc.description.clone());

        v_flex()
            .id("detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p_5()
                    .gap_4()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div().text_xl().font_semibold().child(skill.name.clone()),
                                    )
                                    .when(has_update, |this| {
                                        this.child(Tag::info().small().child("Update available"))
                                    })
                                    .when(status != "tracked", |this| {
                                        this.child(
                                            if status == "missing" {
                                                Tag::danger()
                                            } else {
                                                Tag::warning()
                                            }
                                            .small()
                                            .child(status_label(&status)),
                                        )
                                    }),
                            )
                            .when_some(description, |this, description| {
                                this.child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(description),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new("update-one")
                                    .small()
                                    .map(|this| {
                                        if has_update {
                                            this.primary()
                                        } else {
                                            this.outline()
                                        }
                                    })
                                    .icon(Lucide::CircleArrowUp)
                                    .label("Update")
                                    .disabled(busy || status == "untracked")
                                    .on_click(cx.listener({
                                        let scope = scope.clone();
                                        let name = skill.name.clone();
                                        move |this, _, window, cx| {
                                            this.update_skills(
                                                scope.clone(),
                                                vec![name.clone()],
                                                window,
                                                cx,
                                            )
                                        }
                                    })),
                            )
                            .child(
                                Button::new("remove-one")
                                    .small()
                                    .outline()
                                    .icon(Lucide::Trash)
                                    .label("Remove")
                                    .disabled(busy)
                                    .on_click(cx.listener({
                                        let skill = skill.clone();
                                        move |this, _, window, cx| {
                                            this.confirm_remove(skill.clone(), window, cx)
                                        }
                                    })),
                            )
                            .child(
                                Button::new("reveal")
                                    .small()
                                    .ghost()
                                    .icon(Lucide::FolderOpen)
                                    .label(reveal_label)
                                    .on_click({
                                        let path = skill.path.clone();
                                        move |_, _, cx| cx.reveal_path(&path)
                                    }),
                            )
                            .when_some(skill.source.clone(), |this, source| {
                                this.child(
                                    Button::new("open-source")
                                        .small()
                                        .ghost()
                                        .icon(Lucide::Package)
                                        .label(format!("Open {source}"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_source(source.clone(), window, cx)
                                        })),
                                )
                            })
                            .when_some(skill.skills_sh_url(), |this, url| {
                                this.child(div().px_2().text_sm().child(
                                    Link::new("skills-sh").href(url).child("View on skills.sh"),
                                ))
                            }),
                    )
                    .child(info)
                    .child(div().h(px(1.)).bg(cx.theme().border))
                    .child(match doc {
                        None => h_flex()
                            .gap_2()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(Spinner::new().small())
                            .child("Reading SKILL.md…")
                            .into_any_element(),
                        Some(None) => div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("This skill has no SKILL.md.")
                            .into_any_element(),
                        Some(Some(doc)) => TextView::markdown(
                            SharedString::from(format!("doc-{}", skill.path.display())),
                            doc.body,
                        )
                        .selectable(true)
                        .into_any_element(),
                    }),
            )
            .into_any_element()
    }

    /// One source repo: what's installed from it, what has updates, and the
    /// skills it added that aren't installed.
    pub(super) fn render_source(&self, source: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let scope = self.current_scope().cloned().unwrap_or(Scope::Global);
        let state = self.current_state();
        let busy = self.busy.is_some();
        let installed: Vec<_> = state
            .map(|s| {
                s.skills
                    .iter()
                    .filter(|skill| skill.source.as_deref() == Some(source))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let updates: Vec<String> = installed
            .iter()
            .filter(|skill| state.is_some_and(|s| s.has_update(&skill.name)))
            .map(|skill| skill.name.clone())
            .collect();
        let new_count = state.map_or(0, |s| s.new_count(source));
        let checked = state.is_some_and(|s| s.check.report.is_some());
        let preview: Vec<String> = state
            .and_then(|s| s.check.report.as_ref())
            .and_then(|r| r.new_in(source))
            .map(|n| n.preview.clone())
            .unwrap_or_default();
        let repo_url = installed
            .iter()
            .find_map(|s| s.source_url.clone())
            .map(|url| url.trim_end_matches(".git").to_string())
            .or_else(|| {
                installed
                    .iter()
                    .any(|s| s.source_type.as_deref() == Some("github"))
                    .then(|| format!("https://github.com/{source}"))
            });

        let mut facts = vec![format!("{} installed", installed.len())];
        if !updates.is_empty() {
            facts.push(format!(
                "{} with {}",
                updates.len(),
                if updates.len() == 1 {
                    "an update"
                } else {
                    "updates"
                }
            ));
        }
        if new_count > 0 {
            facts.push(format!("{new_count} new since you installed"));
        } else if checked {
            facts.push("nothing new".into());
        }

        let not_installed = self.not_installed(source);
        let available = match self.source_skills.get(source) {
            Some(Remote::Ready(_)) => {
                if not_installed.is_empty() {
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("You have every skill this repo offers.")
                        .into_any_element()
                } else {
                    v_flex()
                        .gap_1()
                        .children(not_installed.iter().map(|skill| {
                            let package = format!("{source}@{}", skill.name);
                            h_flex()
                                .id(SharedString::from(format!("available-{}", skill.name)))
                                .py_2()
                                .gap_3()
                                .border_b_1()
                                .border_color(cx.theme().border)
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div().text_sm().font_medium().child(skill.name.clone()),
                                        )
                                        .when_some(skill.description.clone(), |this, text| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .line_clamp(2)
                                                    .child(text),
                                            )
                                        }),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "install-{}",
                                        skill.name
                                    )))
                                    .small()
                                    .outline()
                                    .label("Install…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_add_dialog(Some(package.clone()), window, cx)
                                    })),
                                )
                        }))
                        .into_any_element()
                }
            }
            Some(Remote::Failed(error)) => div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Couldn’t read the repo: {error}"))
                .into_any_element(),
            _ => h_flex()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(Spinner::new().small())
                .child(if preview.is_empty() {
                    "Reading the repo…".to_string()
                } else {
                    format!("Reading the repo… New: {}", preview.join(", "))
                })
                .into_any_element(),
        };

        let available_title = if new_count > 0 {
            format!("New skills ({})", not_installed.len().max(new_count))
        } else {
            "Not installed".to_string()
        };

        v_flex()
            .id("source-detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p_5()
                    .gap_5()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex().gap_2().child(Icon::new(Lucide::Package)).child(
                                    div().text_xl().font_semibold().child(source.to_string()),
                                ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(facts.join(" · ")),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .when(!updates.is_empty(), |this| {
                                let names = updates.clone();
                                let scope = scope.clone();
                                this.child(
                                    Button::new("update-source")
                                        .small()
                                        .primary()
                                        .icon(Lucide::CircleArrowUp)
                                        .label(format!("Update {}", updates.len()))
                                        .disabled(busy)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.update_skills(
                                                scope.clone(),
                                                names.clone(),
                                                window,
                                                cx,
                                            )
                                        })),
                                )
                            })
                            .when(new_count > 0, |this| {
                                let scope = scope.clone();
                                let source = source.to_string();
                                this.child(
                                    Button::new("install-new")
                                        .small()
                                        .outline()
                                        .icon(Lucide::Plus)
                                        .label(format!("Install {new_count} New"))
                                        .tooltip(format!(
                                            "Runs npx skills update --discover --source {source}"
                                        ))
                                        .disabled(busy)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.install_new_from_source(
                                                scope.clone(),
                                                source.clone(),
                                                window,
                                                cx,
                                            )
                                        })),
                                )
                            })
                            .when_some(repo_url, |this, url| {
                                this.child(
                                    div().px_2().text_sm().child(
                                        Link::new("repo-link").href(url).child("Repository"),
                                    ),
                                )
                            })
                            .child(
                                div().px_2().text_sm().child(
                                    Link::new("source-skills-sh")
                                        .href(format!("https://skills.sh/{source}"))
                                        .child("skills.sh"),
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(section_heading(available_title, cx))
                            .child(available),
                    ),
            )
    }
}

//! The Search skills.sh page: `skills find` results, and the selected one's
//! SKILL.md read with `skills use`, without installing it.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    link::Link,
    scroll::ScrollableElement as _,
    spinner::Spinner,
    tag::Tag,
    text::TextView,
    v_flex,
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
    px,
};

use super::{Remote, SkillsApp, centered_note};
use crate::cli::{self, SearchHit};

impl SkillsApp {
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().trim().to_string();
        if query.is_empty() {
            return;
        }
        self.search.query = query.clone();
        self.search.loading = true;
        self.search.generation += 1;
        let generation = self.search.generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { cli::find(&query) }).await;
            this.update(cx, |this, cx| {
                if this.search.generation != generation {
                    return;
                }
                this.search.loading = false;
                this.search.searched = true;
                match result {
                    Ok((hits, run)) => {
                        this.search.hits = hits;
                        this.search.error = None;
                        this.push_run(run);
                    }
                    Err(err) => {
                        this.search.hits.clear();
                        this.search.error = Some(err.message.clone().into());
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                    }
                }
                // Open the top result so its details are already on screen.
                let keep = this
                    .search
                    .selected
                    .as_ref()
                    .is_some_and(|p| this.search.hits.iter().any(|h| &h.package == p));
                if !keep {
                    this.search.selected = None;
                    if let Some(first) = this.search.hits.first().map(|h| h.package.clone()) {
                        this.select_hit(first, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_hit(&mut self, package: String, cx: &mut Context<Self>) {
        self.search.selected = Some(package.clone());
        cx.notify();
        if matches!(
            self.previews.get(&package),
            Some(Remote::Loading | Remote::Ready(_))
        ) {
            return;
        }
        self.previews.insert(package.clone(), Remote::Loading);
        cx.spawn(async move |this, cx| {
            let job_package = package.clone();
            let result = cx
                .background_spawn(async move { cli::preview(&job_package) })
                .await;
            this.update(cx, |this, cx| {
                let entry = match result {
                    Ok((preview, run)) => {
                        this.push_run(run);
                        Remote::Ready(preview)
                    }
                    Err(err) => {
                        if let Some(run) = err.run {
                            this.push_run(*run);
                        }
                        Remote::Failed(err.message.into())
                    }
                };
                this.previews.insert(package, entry);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn is_installed_anywhere(&self, name: &str) -> bool {
        self.scopes
            .values()
            .any(|state| state.skills.iter().any(|s| s.name == name))
    }

    pub(super) fn render_discover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let search = &self.search;
        let mut rows: Vec<AnyElement> = Vec::with_capacity(search.hits.len());
        for hit in &search.hits {
            let installed = self.is_installed_anywhere(hit.skill_name());
            rows.push(self.render_hit(hit, installed, cx));
        }

        let results = v_flex()
            .id("results")
            .w(px(380.))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(cx.theme().border)
            .overflow_y_scrollbar()
            .map(|this| {
                if search.loading && search.hits.is_empty() {
                    this.child(centered_note(
                        h_flex()
                            .gap_2()
                            .child(Spinner::new().small())
                            .child(format!("Searching for “{}”…", search.query)),
                        cx,
                    ))
                } else if let Some(error) = &search.error {
                    this.child(centered_note(div().px_4().child(error.clone()), cx))
                } else if !search.searched {
                    this.child(centered_note(
                        div().px_4().child("Search by topic, tool or repo."),
                        cx,
                    ))
                } else if search.hits.is_empty() {
                    this.child(centered_note(
                        div().child(format!("No skills found for “{}”.", search.query)),
                        cx,
                    ))
                } else {
                    this.children(rows)
                }
            });

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                v_flex()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        v_flex()
                            .child(div().text_lg().font_semibold().child("Search skills.sh"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Results from npx skills find, ranked by installs."),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Input::new(&self.search_input)
                                        .id("search-input")
                                        .prefix(Icon::new(Lucide::Search).small())
                                        .cleanable(true),
                                ),
                            )
                            .child(
                                Button::new("search")
                                    .label("Search")
                                    .loading(search.loading)
                                    .on_click(cx.listener(|this, _, _, cx| this.run_search(cx))),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(results)
                    .child(self.render_hit_details(cx)),
            )
    }

    fn render_hit(&self, hit: &SearchHit, installed: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("hit-{}", hit.package));
        let selected = self.search.selected.as_deref() == Some(hit.package.as_str());
        h_flex()
            .id(id.clone())
            .px_4()
            .py_2p5()
            .gap_3()
            .cursor_pointer()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |this| this.bg(cx.theme().accent))
            .hover(|this| this.bg(cx.theme().accent.opacity(0.6)))
            .on_click(cx.listener({
                let package = hit.package.clone();
                move |this, _, _, cx| this.select_hit(package.clone(), cx)
            }))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .truncate()
                                    .child(hit.skill_name().to_string()),
                            )
                            .when(installed, |this| {
                                this.child(Tag::secondary().small().child("Installed"))
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(format!("{} · {} installs", hit.source(), hit.installs)),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("{id}-install")))
                    .small()
                    .outline()
                    .label("Install…")
                    .disabled(self.busy.is_some())
                    .on_click(cx.listener({
                        let package = hit.package.clone();
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_add_dialog(Some(package.clone()), window, cx)
                        }
                    })),
            )
            .into_any_element()
    }

    fn render_hit_details(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hit = self
            .search
            .selected
            .as_ref()
            .and_then(|package| self.search.hits.iter().find(|h| &h.package == package));
        let Some(hit) = hit else {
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
                .child("Select a result to read it before installing.")
                .into_any_element();
        };

        let preview = self.previews.get(&hit.package);
        let installed = self.is_installed_anywhere(hit.skill_name());
        let description = match preview {
            Some(Remote::Ready(p)) => p.description.clone(),
            _ => None,
        };

        v_flex()
            .id("hit-detail")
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
                                        div()
                                            .text_xl()
                                            .font_semibold()
                                            .child(hit.skill_name().to_string()),
                                    )
                                    .when(installed, |this| {
                                        this.child(Tag::secondary().small().child("Installed"))
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} · {} installs", hit.source(), hit.installs)),
                            )
                            .when_some(description, |this, text| {
                                this.child(div().pt_1().text_sm().child(text))
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("install-hit")
                                    .small()
                                    .primary()
                                    .icon(Lucide::Plus)
                                    .label("Install…")
                                    .disabled(self.busy.is_some())
                                    .on_click(cx.listener({
                                        let package = hit.package.clone();
                                        move |this, _, window, cx| {
                                            this.open_add_dialog(Some(package.clone()), window, cx)
                                        }
                                    })),
                            )
                            .when_some(hit.url.clone(), |this, url| {
                                this.child(div().px_2().text_sm().child(
                                    Link::new("hit-skills-sh").href(url).child("skills.sh page"),
                                ))
                            }),
                    )
                    .when_some(
                        match preview {
                            Some(Remote::Ready(p)) => p.notes.clone(),
                            _ => None,
                        },
                        |this, notes| {
                            this.child(
                                v_flex()
                                    .gap_1()
                                    .p_3()
                                    .rounded(cx.theme().radius)
                                    .border_1()
                                    .border_color(cx.theme().warning)
                                    .text_sm()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .font_medium()
                                            .text_color(cx.theme().warning)
                                            .child(Icon::new(Lucide::TriangleAlert).small())
                                            .child("Reported by the CLI"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .child(notes),
                                    ),
                            )
                        },
                    )
                    .child(div().h(px(1.)).bg(cx.theme().border))
                    .child(match preview {
                        Some(Remote::Ready(p)) => TextView::markdown(
                            SharedString::from(format!("preview-{}", hit.package)),
                            p.body.clone(),
                        )
                        .selectable(true)
                        .into_any_element(),
                        Some(Remote::Failed(error)) => div()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(format!("Couldn’t read this skill: {error}"))
                            .into_any_element(),
                        _ => h_flex()
                            .gap_2()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(Spinner::new().small())
                            .child("Reading SKILL.md with npx skills use…")
                            .into_any_element(),
                    }),
            )
            .into_any_element()
    }
}

//! UI integration test: drives the real window against a fake `npx`, and
//! checks that each action runs the matching `skills` command and that the
//! window then shows what the CLI reports.

use std::{fs, path::PathBuf, time::Duration};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::test::{
    TestAppContextExt as _, TestEventExt as _, TestQueryExt as _, TestWindowExt as _,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, MouseButton, TestAppContext, Window,
    WindowBounds, WindowOptions, px, size,
};
use skills_desk::{app::SkillsApp, config::Appearance};

fn calls(log: &PathBuf) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn ran(log: &PathBuf, command: &str) -> bool {
    calls(log).iter().any(|line| line == command)
}

/// Click an element found by its accessible name.
fn click_label(window: &mut Window, label: &str, cx: &mut App) {
    window.render_frame(cx);
    let at = window.find_by_label(label).bounds().center();
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

fn act(cx: &mut TestAppContext, window: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App)) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        f(window, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn manages_global_skills_through_the_cli(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("skills-desk-ui-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("skills")).unwrap();
    let state = dir.join("state");
    let log = dir.join("log");
    fs::write(&state, "alpha\nbeta\n").unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-npx");
    // SAFETY: set before any thread reads the environment; this is the only test.
    unsafe {
        std::env::set_var("SKILLS_DESK_NPX", &fixture);
        std::env::set_var("FAKE_STATE", &state);
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_UPDATED", dir.join("updated"));
        std::env::set_var("FAKE_SKILLS", dir.join("skills"));
        std::env::set_var("SKILLS_DESK_CONFIG", dir.join("config.json"));
    }

    cx.update(gpui_kit::init);
    let (handle, app) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(1380.), px(820.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| SkillsApp::new(window, cx)),
            )
        })
        .await
        .expect("open window");
    let window = handle;
    let settle = Duration::from_secs(5);
    let idle = |app: &SkillsApp| !app.is_busy() && !app.is_checking();

    // Opening the window lists global skills, then checks them for updates.
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        app.visible_skill_names().len() == 2 && app.check_report().is_some()
    })
    .await;
    assert_eq!(
        calls(&log),
        ["-y skills ls --json -g", "-y skills check -g"]
    );
    cx.update(|cx| {
        let report = app.read(cx).check_report().unwrap().clone();
        assert_eq!(report.updates, ["beta"]);
        assert_eq!(report.new_in("acme/skills").map(|n| n.count), Some(2));
    });

    // Selecting the repo shows its skills and the repo: its new skills come from resolveSource().
    act(cx, window, |window, cx| {
        window.click("repo-acme/skills", cx)
    });
    cx.wait_for(window, settle, |_, cx| {
        app.read(cx).available_from("acme/skills").is_some()
    })
    .await;
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(app.selected_source(), Some("acme/skills"));
        assert_eq!(
            app.available_from("acme/skills").unwrap(),
            ["gamma", "delta"]
        );
    });
    assert!(
        calls(&log)
            .iter()
            .any(|c| c.starts_with("api ") && c.contains("\"op\":\"resolve\""))
    );

    // Update 1 updates only the skill the check flagged.
    act(cx, window, |window, cx| window.click("update-source", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.check_report().is_some_and(|r| r.updates.is_empty())
    })
    .await;
    assert!(ran(&log, "-y skills update beta -y -g"));

    // Install 2 New runs the CLI's discover command for this repo.
    act(cx, window, |window, cx| window.click("install-new", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().len() == 4
    })
    .await;
    assert!(ran(
        &log,
        "-y skills update --discover --source acme/skills -y -g"
    ));
    cx.update(|cx| {
        let app = app.read(cx);
        assert!(app.check_report().unwrap().new_skills.is_empty());
        assert_eq!(
            app.available_from("acme/skills").unwrap(),
            Vec::<String>::new()
        );
    });

    // Selecting a row shows it; Remove asks first, then runs `skills remove`.
    act(cx, window, |window, cx| window.click("skill-alpha", cx));
    cx.update(|cx| assert_eq!(app.read(cx).selected_skill_name(), Some("alpha")));
    act(cx, window, |window, cx| window.click("remove-one", cx));
    assert!(
        !calls(&log).iter().any(|c| c.contains("remove")),
        "nothing is removed before confirming"
    );
    act(cx, window, |window, cx| window.click("ok", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && !app.visible_skill_names().contains(&"alpha".to_string())
    })
    .await;
    assert!(ran(&log, "-y skills remove alpha -y -g"));

    // Add Skill with the default agents passes no --agent, like `add -y`.
    act(cx, window, |window, cx| window.click("add", cx));
    act(cx, window, |window, cx| {
        window.click("add-package", cx);
        window.input("acme/skills@zeta", cx);
    });
    act(cx, window, |window, cx| window.click("install", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().contains(&"zeta".to_string())
    })
    .await;
    assert!(ran(&log, "-y skills add acme/skills@zeta -y -g"));

    // Choosing agents: detected ones start checked; the choice becomes --agent.
    act(cx, window, |window, cx| window.click("add", cx));
    act(cx, window, |window, cx| {
        window.click("add-package", cx);
        window.input("acme/skills@eta", cx);
    });
    act(cx, window, |window, cx| {
        click_label(window, "Choose agents", cx)
    });
    act(cx, window, |window, cx| {
        // Eve has no global folder, so a global install doesn't offer it.
        assert!(window.try_find("agent-eve").is_none());
        window.click("agent-claude-code", cx);
    });
    act(cx, window, |window, cx| window.click("install", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().contains(&"eta".to_string())
    })
    .await;
    assert!(ran(
        &log,
        "-y skills add acme/skills@eta -y -g --agent cursor"
    ));

    // Search runs `skills find <query>` and lists the hits.
    act(cx, window, |window, cx| {
        click_label(window, "Search skills.sh", cx)
    });
    act(cx, window, |window, cx| {
        window.click("search-input", cx);
        window.input("react", cx);
        window.press("enter", cx);
    });
    cx.wait_for(window, settle, |_, cx| {
        !app.read(cx).search_results().is_empty()
    })
    .await;
    cx.update(|cx| {
        assert_eq!(app.read(cx).search_results(), ["acme/skills@react-tips"]);
    });
    assert!(ran(&log, "-y skills find react"));
    // The top result opens in the app, read with `skills use` (no install).
    cx.wait_for(window, settle, |_, cx| {
        app.read(cx).has_preview("acme/skills@react-tips")
    })
    .await;
    cx.update(|cx| assert_eq!(app.read(cx).selected_hit(), Some("acme/skills@react-tips")));
    assert!(ran(&log, "-y skills use acme/skills@react-tips"));
    assert!(
        !calls(&log)
            .iter()
            .any(|c| c.contains("add acme/skills@react-tips"))
    );
    act(cx, window, |window, _| {
        assert!(window.try_find("install-hit").is_some());
        assert!(
            window
                .try_find("hit-acme/skills@react-tips-install")
                .is_some()
        );
    });

    // Appearance: Dark switches the theme and is saved in the config file.
    act(cx, window, |window, cx| window.click("appearance-dark", cx));
    cx.update(|cx| {
        assert_eq!(app.read(cx).appearance(), Appearance::Dark);
        assert!(cx.theme().mode.is_dark());
    });
    let config = fs::read_to_string(dir.join("config.json")).unwrap();
    assert!(config.contains("\"appearance\": \"dark\""), "{config}");
    act(cx, window, |window, cx| {
        window.click("appearance-light", cx)
    });
    cx.update(|cx| assert!(!cx.theme().mode.is_dark()));

    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("skills")).unwrap();
    let state = dir.join("state");
    let log = dir.join("log");
    fs::write(&state, "alpha\nbeta\n").unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-npx");
    // SAFETY: set before any thread reads the environment; this is the only test.
    unsafe {
        std::env::set_var("SKILLS_DESK_NPX", &fixture);
        std::env::set_var("FAKE_STATE", &state);
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_UPDATED", dir.join("updated"));
        std::env::set_var("FAKE_SKILLS", dir.join("skills"));
        std::env::set_var("SKILLS_DESK_CONFIG", dir.join("config.json"));
    }

    cx.update(gpui_kit::init);
    let (handle, app) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(1380.), px(820.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| SkillsApp::new(window, cx)),
            )
        })
        .await
        .expect("open window");
    let window = handle;
    let settle = Duration::from_secs(5);
    let idle = |app: &SkillsApp| !app.is_busy() && !app.is_checking();

    // Opening the window lists global skills, then checks them for updates.
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        app.visible_skill_names().len() == 2 && app.check_report().is_some()
    })
    .await;
    assert_eq!(
        calls(&log),
        ["-y skills ls --json -g", "-y skills check -g"]
    );
    cx.update(|cx| {
        let report = app.read(cx).check_report().unwrap().clone();
        assert_eq!(report.updates, ["beta"]);
        assert_eq!(report.new_in("acme/skills").map(|n| n.count), Some(2));
    });

    // Selecting the repo shows its skills and the repo: its new skills come from resolveSource().
    act(cx, window, |window, cx| {
        window.click("repo-acme/skills", cx)
    });
    cx.wait_for(window, settle, |_, cx| {
        app.read(cx).available_from("acme/skills").is_some()
    })
    .await;
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(app.selected_source(), Some("acme/skills"));
        assert_eq!(
            app.available_from("acme/skills").unwrap(),
            ["gamma", "delta"]
        );
    });
    assert!(
        calls(&log)
            .iter()
            .any(|c| c.starts_with("api ") && c.contains("\"op\":\"resolve\""))
    );

    // Update 1 updates only the skill the check flagged.
    act(cx, window, |window, cx| window.click("update-source", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.check_report().is_some_and(|r| r.updates.is_empty())
    })
    .await;
    assert!(ran(&log, "-y skills update beta -y -g"));

    // Install 2 New runs the CLI's discover command for this repo.
    act(cx, window, |window, cx| window.click("install-new", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().len() == 4
    })
    .await;
    assert!(ran(
        &log,
        "-y skills update --discover --source acme/skills -y -g"
    ));
    cx.update(|cx| {
        let app = app.read(cx);
        assert!(app.check_report().unwrap().new_skills.is_empty());
        assert_eq!(
            app.available_from("acme/skills").unwrap(),
            Vec::<String>::new()
        );
    });

    // Selecting a row shows it; Remove asks first, then runs `skills remove`.
    act(cx, window, |window, cx| window.click("skill-alpha", cx));
    cx.update(|cx| assert_eq!(app.read(cx).selected_skill_name(), Some("alpha")));
    act(cx, window, |window, cx| window.click("remove-one", cx));
    assert!(
        !calls(&log).iter().any(|c| c.contains("remove")),
        "nothing is removed before confirming"
    );
    act(cx, window, |window, cx| window.click("ok", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && !app.visible_skill_names().contains(&"alpha".to_string())
    })
    .await;
    assert!(ran(&log, "-y skills remove alpha -y -g"));

    // Add Skill with the default agents passes no --agent, like `add -y`.
    act(cx, window, |window, cx| window.click("add", cx));
    act(cx, window, |window, cx| {
        window.click("add-package", cx);
        window.input("acme/skills@zeta", cx);
    });
    act(cx, window, |window, cx| window.click("install", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().contains(&"zeta".to_string())
    })
    .await;
    assert!(ran(&log, "-y skills add acme/skills@zeta -y -g"));

    // Choosing agents: detected ones start checked; the choice becomes --agent.
    act(cx, window, |window, cx| window.click("add", cx));
    act(cx, window, |window, cx| {
        window.click("add-package", cx);
        window.input("acme/skills@eta", cx);
    });
    act(cx, window, |window, cx| {
        click_label(window, "Choose agents", cx)
    });
    act(cx, window, |window, cx| {
        // Eve has no global folder, so a global install doesn't offer it.
        assert!(window.try_find("agent-eve").is_none());
        window.click("agent-claude-code", cx);
    });
    act(cx, window, |window, cx| window.click("install", cx));
    cx.wait_for(window, settle, |_, cx| {
        let app = app.read(cx);
        idle(app) && app.visible_skill_names().contains(&"eta".to_string())
    })
    .await;
    assert!(ran(
        &log,
        "-y skills add acme/skills@eta -y -g --agent cursor"
    ));

    // Search runs `skills find <query>` and lists the hits.
    act(cx, window, |window, cx| {
        click_label(window, "Search skills.sh", cx)
    });
    act(cx, window, |window, cx| {
        window.click("search-input", cx);
        window.input("react", cx);
        window.press("enter", cx);
    });
    cx.wait_for(window, settle, |_, cx| {
        !app.read(cx).search_results().is_empty()
    })
    .await;
    cx.update(|cx| {
        assert_eq!(app.read(cx).search_results(), ["acme/skills@react-tips"]);
    });
    assert!(ran(&log, "-y skills find react"));
    act(cx, window, |window, _| {
        assert!(
            window
                .try_find("hit-acme/skills@react-tips-install")
                .is_some()
        );
    });

    let _ = fs::remove_dir_all(&dir);
}

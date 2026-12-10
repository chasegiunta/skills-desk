use gpui_kit::component::TitleBar;
use gpui_kit::{
    App, AppContext as _, KeyBinding, Menu, MenuItem, TaskExt as _, WindowBounds, WindowOptions,
    px, size,
};
use skills_desk::{CheckForUpdates, Quit, Refresh, app, config::Config, updater};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            Config::load().appearance.apply(None, cx);

            cx.bind_keys([
                KeyBinding::new("cmd-r", Refresh, Some("SkillsApp")),
                KeyBinding::new("ctrl-r", Refresh, Some("SkillsApp")),
                KeyBinding::new("cmd-q", Quit, None),
            ]);
            cx.on_action(|_: &Quit, cx| cx.quit());

            // Sparkle only exists in the packaged app; without it there is
            // nothing to offer.
            let mut items = Vec::new();
            if updater::start() {
                cx.on_action(|_: &CheckForUpdates, _| updater::check_for_updates());
                items.push(MenuItem::action("Check for Updates…", CheckForUpdates));
                items.push(MenuItem::separator());
            }
            items.extend([
                MenuItem::action("Reload", Refresh),
                MenuItem::separator(),
                MenuItem::action("Quit Skills", Quit),
            ]);
            cx.set_menus([Menu {
                name: "Skills".into(),
                items,
                disabled: false,
            }]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1380.), px(820.)), cx)),
                window_min_size: Some(size(px(1040.), px(520.))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| app::SkillsApp::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

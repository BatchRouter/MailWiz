//! Opt-in visual regression fixtures. Restricted to --demo, with synthetic data.
use super::*;
pub(super) fn step(app: &mut Desk, ctx: &egui::Context) {
    let Some(dir) = std::env::var_os("MAILWIZ_SHOTS") else {
        return;
    };
    let id = egui::Id::new("capture-state");
    let (mut scene, mut frames) = ctx
        .data(|v| v.get_temp::<(usize, u32)>(id))
        .unwrap_or_default();
    let names = [
        "inbox", "settings", "calendar", "compose", "accounts", "gmail", "outlook", "review",
        "compact",
    ];
    if scene >= names.len() {
        return;
    }
    if frames > 5
        && let Some(img) = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        })
    {
        wiz_ui::save_screenshot(
            PathBuf::from(dir).join(format!("{}.png", names[scene])),
            &img,
        )
        .expect("Write demo capture");
        scene += 1;
        frames = 0;
        match scene {
            1 => app.go(View::Appearance),
            2 => app.go(View::Calendar),
            3 => app.go(View::Compose),
            4 => app.go(View::Accounts),
            5 => {
                app.login.account.email = "sample@example.invalid".into();
                app.login.provider = accounts::GOOGLE;
                app.login.browser = true;
            }
            6 => {
                app.login.provider = accounts::MICROSOFT;
            }
            7 => {
                let invite = app.p.mail[2].data.calendar.clone();
                app.import(&invite);
            }
            8 => {
                app.go(View::Inbox);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(685., 515.)))
            }
            _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
    frames += 1;
    if frames == 6 {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
    }
    ctx.data_mut(|v| v.insert_temp(id, (scene, frames)));
    ctx.request_repaint_after(Duration::from_millis(70));
}

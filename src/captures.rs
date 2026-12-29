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
        "inbox",
        "settings",
        "calendar",
        "compose",
        "accounts",
        "gmail",
        "outlook",
        "review",
        "compact",
        "undo",
        "compact-compose",
        "compact-people",
        "people",
        "edit-person",
        "newsletter",
        "attachment",
        "search",
        "sv-inbox",
        "compact-calendar",
        "sv-calendar",
        "calendar-sync",
        "compact-accounts",
        "compact-outlook",
        "calendar-day",
        "palette",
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
            3 => {
                app.go(View::Compose);
                app.p.draft=Draft {
                    from: "alex@example.org".into(),
                    to:"mira@example.org".into(),
                    subject:"Weekend on the coast".into(),
                    body:"Hi Mira,\n\nCoffee and camera are packed. I’ve attached the ferry timetable. See you at nine!\n\nAlex".into(),
                    files:vec![mailwiz_delivery::OutgoingFile::from_bytes("Ferry timetable.txt",b"Saturday 09:30".to_vec()).unwrap()],
                    ..Default::default()
                };
            }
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
            9 => {
                app.go(View::Compose);
                app.pending_send = Some(submission::PendingSend::sample(app));
            }
            10 => {
                app.go(View::Compose);
                app.notice.clear();
            }
            11 => app.go(View::People),
            12 => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1230., 770.))),
            13 => app
                .people
                .start(&app.p.book, "Mira Lind", "mira@example.org"),
            14 => {
                app.folder(Folder::Inbox);
                app.select(4);
            }
            15 => app.select(3),
            16 => {
                app.folder(Folder::All);
                app.query = "has:attachment OR subject:weekend".into();
            }
            17 => {
                app.folder(Folder::Inbox);
                app.p.appearance.sv = true;
            }
            18 => {
                app.p.appearance.sv = false;

                app.go(View::Calendar);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(610., 440.)));
            }
            19 => {
                app.p.appearance.sv = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1400., 830.)));
            }
            20 => {
                app.p.appearance.sv = false;
                app.calendar_dialog = Some(Default::default());
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(685., 515.)));
            }
            21 => {
                app.go(View::Accounts);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(610., 440.)));
            }
            22 => {
                app.login.account.email = "sample@example.invalid".into();
                app.login.provider = accounts::MICROSOFT;
                app.login.browser = true;
            }
            23 => {
                app.go(View::Calendar);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1230., 770.)));
                let day = chrono::Local::now().format("%Y%m%d");
                app.p.agenda.import(&format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:{day}T173000\nDTEND:{day}T183000\nSUMMARY:Pick up prints\nLOCATION:Studio North\nEND:VEVENT\nEND:VCALENDAR")).expect("Synthetic day view");
            }
            24 => {
                app.go(View::Inbox);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1230., 770.)));
                app.demo_commands(ctx);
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

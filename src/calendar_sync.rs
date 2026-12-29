//! Calendar consent and incoming snapshots never share a mail token or a file UID.
use crate::{Button, Change, Desk, Icon, Job, Secret, View, egui, t};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use mailwiz_agenda::linked::{Entry, Snapshot, Source, Span};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) const FORMATS: &[&str] = &["ics", "ical", "icalendar", "vcs", "csv", "tsv"];
const INVALID: &str = "Unsupported calendar data. The previous calendar is unchanged.";

fn string<'a>(item: &'a Value, name: &str) -> Result<&'a str, &'static str> {
    match &item[name] {
        Value::Null => Ok(""),
        Value::String(value) => Ok(value),
        _ => Err(INVALID),
    }
}
fn timestamp(v: &Value, ms: bool) -> Result<DateTime<Utc>, &'static str> {
    let s = string(v, "dateTime")?;
    let time = if ms {
        // The Graph request explicitly asks for UTC. A naive local time cannot
        // safely be guessed if the server responds with a different zone.
        if string(v, "timeZone")? != "UTC" {
            return Err(INVALID);
        }
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
            .map_err(|_| INVALID)?
            .and_utc()
    } else {
        DateTime::parse_from_rfc3339(s)
            .map_err(|_| INVALID)?
            .to_utc()
    };
    (2..=9998)
        .contains(&time.year())
        .then_some(time)
        .ok_or(INVALID)
}
fn date(v: &Value) -> Result<NaiveDate, &'static str> {
    let s = string(v, "date")?;
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| INVALID)?;
    (s.len() == 10 && (2..=9998).contains(&d.year()))
        .then_some(d)
        .ok_or(INVALID)
}

fn entry(item: Value, ms: bool, key: &str) -> Result<Entry, &'static str> {
    let raw = string(&item, "id")?;
    if raw.is_empty() || raw.len() > 4096 || raw.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let id = format!("{:x}", Sha256::digest(format!("{key}/{raw}")));
    let title = string(&item, if ms { "subject" } else { "summary" })?.to_owned();
    let location = &item["location"];
    let place = if ms {
        if !location.is_object() && !location.is_null() {
            return Err(INVALID);
        }
        string(location, "displayName")?
    } else {
        string(&item, "location")?
    }
    .to_owned();
    let (a, b) = (&item["start"], &item["end"]);
    let span = if !ms && (!a["date"].is_null() || !b["date"].is_null()) {
        if !a["dateTime"].is_null() || !b["dateTime"].is_null() {
            return Err(INVALID);
        }
        Span::Days(date(a)?, date(b)?)
    } else {
        let (from, to) = (timestamp(a, ms)?, timestamp(b, ms)?);
        if ms && item["isAllDay"].as_bool().ok_or(INVALID)? {
            if from.time() != chrono::NaiveTime::MIN || to.time() != chrono::NaiveTime::MIN {
                return Err(INVALID);
            }
            Span::Days(from.date_naive(), to.date_naive())
        } else {
            Span::Timed(from, to)
        }
    };
    Ok(Entry {
        id,
        title,
        place,
        span,
    })
}

fn fetch(form: Form) -> Result<Change, String> {
    let today = Local::now().date_naive();
    let boundary = |d: NaiveDate| {
        d.and_time(chrono::NaiveTime::MIN)
            .and_local_timezone(Local)
            .earliest()
            .ok_or(INVALID)
            .map(|d| d.to_utc().to_rfc3339_opts(SecondsFormat::Secs, true))
    };
    let ms = form.microsoft;
    let feed = mailwiz_signin::calendar(
        ms,
        form.email.trim(),
        &form.id,
        &form.secret,
        &boundary(today - Days::new(30))?,
        &boundary(today + Days::new(91))?,
    )?;
    map_feed(form, feed)
}

fn map_feed(form: Form, feed: mailwiz_signin::CalendarFeed) -> Result<Change, String> {
    let ms = form.microsoft;
    let key = format!(
        "{:x}",
        Sha256::digest(format!("calendar/{ms}/{}", feed.account_id))
    );
    if form.expected.is_some_and(|id| id != key)
        || !feed.address.eq_ignore_ascii_case(form.email.trim())
    {
        return Err("The provider returned a different account. No changes were made.".into());
    }
    let entries = feed
        .events
        .into_iter()
        .map(|v| entry(v, ms, &key))
        .collect::<Result<Vec<_>, _>>()?;
    let source = Source {
        microsoft: ms,
        address: feed.address,
        key,
        updated: Utc::now().timestamp(),
    };
    Ok(Change::Calendar(Box::new(Snapshot::new(source, entries)?)))
}

#[derive(Default)]
struct Form {
    microsoft: bool,
    email: String,
    expected: Option<String>,
    id: String,
    secret: Secret,
}
#[derive(Default)]
pub(super) struct Dialog {
    form: Form,
    review: Option<Snapshot>,
    removing: bool,
    error: String,
}

fn provider(ms: bool) -> &'static str {
    if ms { "Outlook" } else { "Google" }
}
fn subject(s: &Source) -> String {
    format!("{} · {}", provider(s.microsoft), s.address)
}

impl Desk {
    pub(super) fn review_calendar(&mut self, snapshot: Snapshot) {
        let sv = self.p.appearance.sv;
        if self.view != View::Calendar
            || self.p.agenda.reviewing()
            || self.calendar_dialog.is_some()
        {
            self.notice = t(
                sv,
                "Calendar review expired. Sync again.",
                "Kalendergranskningen gick ut. Synka igen.",
            )
            .into();
            return;
        }
        self.calendar_dialog = Some(Dialog {
            review: Some(snapshot),
            ..Default::default()
        });
    }
    pub(super) fn calendar_overlay(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.calendar_dialog.take() else {
            return;
        };
        let sv = self.p.appearance.sv;
        let tr = |en, sw| t(sv, en, sw);
        let mut close = false;
        let mut apply = false;
        let mut start = false;
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(16);
        let modal = egui::Modal::new("calendar-access".into()).frame(frame).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width()-72.).clamp(240.,480.));
            ui.spacing_mut().item_spacing.y=7.;
            ui.horizontal(|ui|{
                ui.label(wiz_ui::fonts::heading(ui.ctx(),tr("Calendar sync","Kalendersynk")).size(20.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    close=ui.add(Button::icon(Icon::Close,tr("Close","Stäng"))).clicked();
                });
            });
            egui::ScrollArea::vertical().id_salt(("calendar-body",dialog.review.is_some()))
                .max_height((ctx.content_rect().height()-124.).max(125.)).show(ui,|ui|{
                if let Some(snapshot)=&dialog.review{
                    ui.strong(subject(snapshot.source()));
                    match self.p.agenda.compare(snapshot){
                        Err(e)=>{ui.label(e);}
                        Ok(delta)=>{
                            ui.label(format!("{} {}   ·   {} {}   ·   {} {}",delta.added,tr("new","nya"),delta.updated,tr("changed","ändrade"),delta.removed,tr("removed","borttagna")));
                            ui.label(if dialog.removing{
                                tr("Remove this calendar’s synced copies from this device? Your provider and local events stay unchanged.","Ta bort synkade kopior från denna enhet? Leverantören och lokala händelser påverkas inte.")
                            }else{
                                tr("Replace this account’s synced copies with the list below. Events outside the new range also leave this device. Local events stay unchanged.","Ersätt kontots synkade kopior med listan nedan. Även äldre kopior utanför perioden tas bort. Lokala händelser påverkas inte.")
                            });
                            ui.horizontal_wrapped(|ui|{
                                let label=if dialog.removing{tr("Remove copies","Ta bort kopior")}else{tr("Apply changes","Verkställ")};
                                apply=ui.add_enabled(!self.demo && self.job.is_none(),Button::primary(Icon::Check,label)).clicked();
                                close|=ui.add(Button::quiet(Icon::Close,tr("Cancel","Avbryt"))).clicked();
                            });
                            ui.separator();
                            for (time,all_day,title,place) in snapshot.rows(){
                                ui.horizontal_wrapped(|ui|{
                                    ui.strong(time.format(if all_day{"%Y-%m-%d"}else{"%Y-%m-%d %H:%M"}).to_string());
                                    ui.add(egui::Label::new(title).wrap());
                                    if !place.is_empty(){ui.small(place);}
                                });
                            }
                        }
                    }
                } else {
                    for s in self.p.agenda.sources(){
                        ui.horizontal_wrapped(|ui|{
                            ui.strong(subject(&s));
                            if let Some(when)=DateTime::from_timestamp(s.updated,0){
                                ui.small(when.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string());
                            }
                            if ui.add(Button::icon(Icon::Refresh,tr("Use this account","Välj kontot"))).clicked(){
                                dialog.form=Form{microsoft:s.microsoft,email:s.address.clone(),expected:Some(s.key.clone()),..Default::default()};
                                dialog.error.clear();
                            }
                            if ui.add(Button::icon(Icon::Trash,tr("Remove copies","Ta bort kopior"))).clicked(){
                                dialog.review=Snapshot::new(s,vec![]).ok();
                                dialog.removing=true;
                            }
                        });
                    }
                    if dialog.review.is_some(){ui.ctx().request_repaint();return;}
                    let f=&mut dialog.form;
                    ui.horizontal_wrapped(|ui|{
                        for ms in [false,true]{
                            if ui.add(Button::tab(ms==f.microsoft,Icon::Calendar,provider(ms))).clicked() && ms!=f.microsoft{
                                *f=Form{microsoft:ms,..Default::default()};
                                dialog.error.clear();
                            }
                        }
                    });
                    ui.label(tr("Review your primary calendar from 30 days ago to 90 days ahead.","Granska huvudkalendern från 30 dagar bakåt till 90 dagar framåt."));
                    ui.strong(tr("Email address","E-postadress"));
                    if ui.add(wiz_ui::text_edit(ui,&mut f.email).desired_width(f32::INFINITY).char_limit(320)).changed(){
                        f.expected=None;
                        f.id.clear();f.secret=Secret::default();
                        dialog.error.clear();
                    }
                    let bundled=mailwiz_signin::configured(f.microsoft);
                    if !bundled{
                        ui.horizontal_wrapped(|ui|{
                            let label=if f.microsoft{tr("Load Entra manifest","Läs in Entra-manifest")}else{tr("Load Google Desktop JSON","Läs in Google Desktop JSON")};
                            if ui.add_enabled(!self.demo,Button::secondary(Icon::Open,label)).clicked()
                                && let Some(file)=rfd::FileDialog::new().add_filter("JSON",&["json"]).pick_file(){
                                let result=if f.microsoft{
                                    mailwiz_signin::read_microsoft_desktop(&file).map(|id|(id,Secret::default()))
                                }else{mailwiz_signin::read_google_desktop(&file)};
                                f.id.clear();f.secret=Secret::default();
                                match result{
                                    Ok((id,secret))=>{f.id=id; f.secret=secret;dialog.error.clear();}
                                    Err(msg)=>dialog.error=msg,
                                }
                            }
                            if !f.id.is_empty(){ui.small(tr("Registration loaded","Registrering inläst"));}
                        });
                        if f.microsoft{
                            ui.add(wiz_ui::text_edit(ui,&mut f.id).hint_text(tr("Application (client) ID","Program-ID (klient-ID)")).char_limit(80).desired_width(f32::INFINITY));
                        }
                    }
                    if self.demo {ui.small(tr("Demo only · Sign-in is disabled.","Demo · Inloggning är avstängd."));}
                    let valid=mailwiz_signin::validate(f.microsoft,&f.email,&f.id,&f.secret).is_ok();
                    start=ui.add_enabled(valid && !self.demo && self.job.is_none(),
                        Button::primary(Icon::Network,tr("Continue in browser","Fortsätt i webbläsaren"))).clicked();
                    ui.small(tr("Read-only · Separate sign-in · Refresh manually with Sync","Endast läsning · Separat inloggning · Uppdatera med Synka"));
                }
                if !dialog.error.is_empty(){ui.colored_label(wiz_ui::palette(ui.ctx()).danger,&dialog.error);}
            });
        });
        if close || modal.should_close() {
            return;
        }
        if start && !self.demo && self.job.is_none() {
            self.notice.clear();
            self.job = Some(Job::sign_in(
                ctx,
                tr("Reading calendar…", "Läser kalender…"),
                move || fetch(dialog.form),
            ));
        } else if apply && !self.demo && self.job.is_none() {
            if let Some(snapshot) = dialog.review.take() {
                match self.p.agenda.apply_snapshot(snapshot) {
                    Ok(()) => {
                        self.dirty();
                        self.notice = tr("Calendar updated.", "Kalendern uppdaterad.").into();
                    }
                    Err(e) => self.notice = e.into(),
                }
            }
        } else {
            self.calendar_dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
#[path = "calendar_sync_tests.rs"]
mod tests;

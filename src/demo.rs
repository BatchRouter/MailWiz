use crate::{
    sandbox,
    store::{Item, Profile},
};
const MAIL: &[(&str, &str, &str, &str)] = &[
    (
        "Mira Lind",
        "mira",
        "A quiet weekend on the coast",
        "Hi Alex,\n\nI've booked the little cabin by the harbour. The ferry leaves at 09:30 on Saturday, so let's meet at the east pier at nine.\n\nCould you bring the coffee and that old film camera? I'll take care of breakfast and pick up the keys on Friday.\n\nSee you by the water,\nMira",
    ),
    (
        "Jonas Bell",
        "jonas",
        "Re: Studio lighting",
        "The warm lamps came in this morning. I tested them with the paper backdrop and sent a few samples to the team.",
    ),
    (
        "Studio North",
        "studio",
        "Your invitation to Open Studio",
        "Join us for a morning of drawing and coffee. Add the event to your calendar if you can make it.",
    ),
    (
        "Noah Ellis",
        "noah",
        "Print review · final details",
        "The blue cover works beautifully in print. Shall we review the proofs on Thursday?",
    ),
    (
        "Alice Martin",
        "alice",
        "Field notes from the islands",
        "A few stories from this month's field trip. The lighthouse is finally open again.",
    ),
    (
        "Lina Zhou",
        "lina",
        "Lunch next Wednesday?",
        "There's a new café across the street. Let me know if 12:30 works for you.",
    ),
    (
        "Northline Rail",
        "tickets",
        "Your journey confirmation",
        "Your reservation is confirmed. Your carriage number is 3 and your seat is 18A.",
    ),
    (
        "Eli Anders",
        "eli",
        "Tack för senast!",
        "Hej Alex!\n\nTack för en härlig dag. Vi ses snart igen.\n\nEli",
    ),
];
pub fn load() -> Profile {
    let mut p = Profile {
        book: crate::people::Book::demo(),
        ..Default::default()
    };
    let now = chrono::Local::now();
    for (i, (name, user, subject, body)) in MAIL.iter().enumerate() {
        let date = now - chrono::Duration::minutes([5, 29, 55, 120, 240, 1500, 1610, 2840][i]);
        let mut mime = format!(
            "From: {name} <{user}@example.org>\r\nTo: Alex <alex@example.org>\r\nSubject: {subject}\r\nDate: {}\r\nMIME-Version: 1.0\r\n",
            date.to_rfc2822()
        );
        if i == 2 || i == 3 {
            let start = (now + chrono::Duration::days(3)).format("%Y%m%d");
            let part = if i == 2 {
                format!(
                    "Content-Type: text/calendar; charset=utf-8\r\n\r\nBEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:demo@studio.example\r\nDTSTART:{start}T100000\r\nDTEND:{start}T120000\r\nSUMMARY:Open Studio\r\nLOCATION:North Gallery\r\nEND:VEVENT\r\nEND:VCALENDAR"
                )
            } else {
                "Content-Type: text/plain; name=notes.txt\r\nContent-Disposition: attachment; filename=notes.txt\r\n\r\nSynthetic print notes".into()
            };
            mime += &format!(
                "Content-Type: multipart/mixed; boundary=example\r\n\r\n--example\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n--example\r\n{part}\r\n--example--\r\n"
            );
        } else if i == 4 {
            mime += &format!(
                "Content-Type: text/html; charset=utf-8\r\n\r\n<h2>December journal</h2><p>{body}</p><img src=\"https://example.invalid/pixel\"><p><a href=\"https://example.org/notes\">Field notes</a></p>"
            );
        } else {
            mime += &format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{body}")
        }
        if let Ok(rows) = sandbox::parse(mime.as_bytes()) {
            for d in rows {
                let mut item = Item::new(d, "");
                item.starred = matches!(i, 0 | 3);
                item.read = !matches!(i, 1 | 2 | 4);
                p.mail.push(item);
            }
        }
    }
    seed_calendar(&mut p, now.date_naive());
    p
}

fn seed_calendar(p: &mut Profile, today: chrono::NaiveDate) {
    use chrono::Datelike;
    let mut source = String::from("BEGIN:VCALENDAR\nVERSION:2.0\n");
    for (i, (date, hour, title, place)) in [
        (2, 9, "Team coffee", "Studio North"),
        (5, 11, "Photo walk", "West pier"),
        (9, 10, "Print review", "Studio North"),
        (12, 12, "Lunch with Lina", "Corner café"),
        (16, 9, "Design review", "Studio North"),
        (18, 16, "Gallery visit", "Arts centre"),
        (22, 11, "Book club", "Library"),
        (25, 9, "Coastal walk", "Harbour"),
        (today.day(), 10, "Studio check-in", "Studio North"),
        (today.day(), 14, "Call Mira", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let d = today.with_day(date).unwrap().format("%Y%m%d").to_string();
        source += &format!(
            "BEGIN:VEVENT\nUID:demo{i}@example.invalid\nDTSTART:{d}T{hour:02}0000\nDTEND:{d}T{hour:02}3000\nSUMMARY:{title}\nLOCATION:{place}\nEND:VEVENT\n"
        );
    }
    for (date, title) in [
        (7, "Order paper"),
        (20, "Send proofs"),
        (27, "Pick up tickets"),
    ] {
        let d = today.with_day(date).unwrap().format("%Y%m%d").to_string();
        source += &format!(
            "BEGIN:VTODO\nUID:task{date}@example.invalid\nDUE;VALUE=DATE:{d}\nSUMMARY:{title}\nEND:VTODO\n"
        );
    }
    source += "END:VCALENDAR\n";
    let _ = p.agenda.import(&source);
    p.agenda.reset_view();
}

#[cfg(test)]
#[test]
fn sample_month_works_for_every_date_and_starts_without_review() {
    for d in [1, 2, 20, 28, 29] {
        let mut profile = Profile::default();
        seed_calendar(
            &mut profile,
            chrono::NaiveDate::from_ymd_opt(2028, 2, d).unwrap(),
        );
        assert_eq!(profile.agenda.len(), 13);
        assert!(!profile.agenda.reviewing());
    }
}

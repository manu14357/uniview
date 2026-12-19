//! Messages in Outlook's own formats, built here: `.msg` and `winmail.dat`.

use uniview_cfb::Writer;
use uniview_email::{Detail, Mailbox, Message};

fn with<T>(data: Vec<u8>, check: impl FnOnce(&Message) -> T) -> T {
    let mut mailbox = Mailbox::open(data).unwrap();
    check(mailbox.message(0))
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// 2026-12-11 16:30 UTC as a Windows file time, and in milliseconds since 1970.
const FILE_TIME: u64 = 134_414_802_000_000_000;
const TIME: f64 = 1_797_006_600_000.0;

/// The table of short properties, behind a header of `header` bytes.
fn table(header: usize, entries: &[(u16, u16, u64)]) -> Vec<u8> {
    let mut out = vec![0; header];
    for (tag, kind, value) in entries {
        out.extend(kind.to_le_bytes());
        out.extend(tag.to_le_bytes());
        out.extend(6u32.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out
}

/// Adds the properties of a message in a storage: texts by tag.
fn add(mut writer: Writer, storage: &str, header: usize, texts: &[(u16, &str)], numbers: &[(u16, u16, u64)]) -> Writer {
    for (tag, text) in texts {
        writer = writer.stream(&format!("{storage}__substg1.0_{tag:04X}001F"), &wide(text));
    }
    writer.stream(&format!("{storage}__properties_version1.0"), &table(header, numbers))
}

fn sample() -> Writer {
    let writer = add(
        Writer::new(),
        "",
        32,
        &[
            (0x001a, "IPM.Note"),
            (0x0037, "\u{1}\u{5}RE: Pläne"),
            (0x0c1a, "Jane Doe"),
            (0x0c1f, "/O=EXCHANGELABS/CN=JANE@X"),
            (0x5d01, "jane@example.com"),
            (0x1000, "The text"),
        ],
        &[(0x0039, 0x40, FILE_TIME), (0x3fde, 3, 1252)],
    );
    let writer = writer.stream("__substg1.0_10130102", b"<html><body>Pl\xe4ne <img src=\"cid:logo@x\"></body></html>");
    let writer = add(writer, "__recip_version1.0_#00000000/", 8, &[(0x3001, "'Bob'"), (0x39fe, "bob@example.com")], &[(0x0c15, 3, 1)]);
    let writer = add(writer, "__recip_version1.0_#00000001/", 8, &[(0x3001, "carl@example.com"), (0x3003, "CARL@example.com")], &[(0x0c15, 3, 2)]);
    let writer = add(writer, "__attach_version1.0_#00000000/", 8, &[(0x3707, "logo.png"), (0x3712, "logo@x")], &[(0x7ffe, 11, 1)]);
    let writer = writer.stream("__attach_version1.0_#00000000/__substg1.0_37010102", PNG);
    let writer = add(writer, "__attach_version1.0_#00000001/", 8, &[(0x3704, "PLAN~1.PDF"), (0x3707, "Plan für Halle.pdf"), (0x370e, "application/pdf")], &[]);
    let writer = writer.stream("__attach_version1.0_#00000001/__substg1.0_37010102", &[7; 5000]);
    let inside = "__attach_version1.0_#00000002/__substg1.0_3701000D/";
    let writer = add(writer, "__attach_version1.0_#00000002/", 8, &[(0x3001, "Old name")], &[(0x3705, 3, 5)]);
    add(writer, inside, 24, &[(0x0037, "Inner mail"), (0x1000, "inside")], &[(0x0039, 0x40, FILE_TIME)])
}

#[test]
fn a_usual_message() {
    with(sample().finish(), |message| {
        assert_eq!(message.subject, "RE: Pläne");
        assert_eq!((message.from[0].name.as_str(), message.from[0].address.as_str()), ("Jane Doe", "jane@example.com"));
        assert_eq!((message.to[0].name.as_str(), message.to[0].address.as_str()), ("Bob", "bob@example.com"));
        assert_eq!((message.cc[0].name.as_str(), message.cc[0].address.as_str()), ("", "CARL@example.com"));
        assert_eq!(message.date, Some(TIME));
        assert_eq!(message.text.as_deref(), Some("The text"));
        assert_eq!(message.html.as_deref(), Some("<html><body>Pläne <img src=\"data:image/png;base64,iVBORw0KGgo=\"></body></html>"));
        let names: Vec<_> = message.attachments.iter().map(|a| (a.name.as_str(), a.shown)).collect();
        assert_eq!(names, [("logo.png", true), ("Plan für Halle.pdf", false), ("Inner mail.msg", false)]);
        assert_eq!(message.attachments[1].content.read(), [7; 5000]);
        // A message inside can be opened, and saved, on its own.
        with(message.attachments[2].content.read(), |inner| {
            assert_eq!((inner.subject.as_str(), inner.text.as_deref(), inner.date), ("Inner mail", Some("inside"), Some(TIME)));
        });
    });
}

#[test]
fn texts_in_a_code_page() {
    let message = |page: u64, subject: &[u8]| {
        let file = Writer::new().stream("__substg1.0_0037001E", subject).stream("__properties_version1.0", &table(32, &[(0x3ffd, 3, page)]));
        with(file.finish(), |message| message.subject.clone())
    };
    assert_eq!(message(1251, b"\xcf\xf0\xe8"), "При");
    assert_eq!(message(932, b"\x93\xfa\x96\x7b"), "日本");
    assert_eq!(message(65001, "é".as_bytes()), "é");
    assert_eq!(message(65001, b"\xe9t\xe9"), "été");
    assert_eq!(message(0, b"\xe9"), "é");
}

#[test]
fn what_is_missing_comes_from_elsewhere() {
    let headers = "From: Ann <ann@example.com>\r\nTo: b@example.com\r\nDate: Fri, 11 Dec 2026 16:30:00 +0000\r\n";
    let file = add(Writer::new(), "", 32, &[(0x007d, headers), (0x0c1a, "Ann")], &[]).finish();
    with(file, |message| {
        assert_eq!((message.from[0].address.as_str(), message.to[0].address.as_str()), ("ann@example.com", "b@example.com"));
        assert_eq!(message.date, Some(TIME));
    });
    let file = add(Writer::new(), "", 32, &[(0x0e04, "Bob; carl@example.com"), (0x0e03, "")], &[]).finish();
    with(file, |message| assert_eq!((message.to[0].name.as_str(), message.to[1].address.as_str(), message.cc.len()), ("Bob", "carl@example.com", 0)));
}

/// Rich text, packed without any references back.
fn packed(rtf: &[u8]) -> Vec<u8> {
    let body: Vec<u8> = rtf.chunks(8).flat_map(|chunk| [&[0], chunk].concat()).collect();
    [&(body.len() as u32 + 12).to_le_bytes()[..], &(rtf.len() as u32).to_le_bytes(), b"LZFu", &[0; 4], &body].concat()
}

#[test]
fn rich_text() {
    let message = |rtf: &[u8]| add(Writer::new(), "", 32, &[], &[]).stream("__substg1.0_10090102", &packed(rtf)).finish();
    with(message(br"{\rtf1\ansi\fromhtml1 {\*\htmltag64 <p>}Hi{\*\htmltag72 </p>}}"), |m| assert_eq!(m.html.as_deref(), Some("<p>Hi</p>")));
    with(message(br"{\rtf1\ansi\fromtext Hi\par}"), |m| assert_eq!((m.html.is_none(), m.text.as_deref()), (true, Some("Hi\n"))));
    with(message(br"{\rtf1\ansi {\b Hi}}"), |m| assert!(m.html.as_deref().unwrap().contains("font-weight:bold;\">Hi<")));
}

#[test]
fn meetings_show_when_and_where() {
    let names: Vec<u8> = [0x8208u32, 0x820d].iter().enumerate().flat_map(|(i, number)| [number.to_le_bytes(), [6, 0, i as u8, 0]].concat()).collect();
    let file = add(Writer::new(), "", 32, &[(0x001a, "IPM.Appointment"), (0x8000, "Room 5")], &[(0x8001, 0x40, FILE_TIME)]);
    with(file.stream("__nameid_version1.0/__substg1.0_00030102", &names).finish(), |message| {
        assert!(matches!(&message.details[..], [("Where", Detail::Text(place)), ("Start", Detail::Time(TIME))] if place == "Room 5"));
    });
}

#[test]
fn tasks_are_due_on_a_day() {
    let names = [&0x8105u32.to_le_bytes()[..], &[6, 0, 0, 0]].concat();
    let file = add(Writer::new(), "", 32, &[(0x001a, "IPM.Task")], &[(0x8000, 0x40, FILE_TIME)]);
    with(file.stream("__nameid_version1.0/__substg1.0_00030102", &names).finish(), |message| {
        assert!(matches!(message.details[..], [("Due", Detail::Day(TIME))]));
        assert!(uniview_email::describe(message).contains("\"day\":"));
    });
}

#[test]
fn a_signed_message_is_unwrapped() {
    let inside = b"Content-Type: multipart/signed; boundary=a\r\n\r\n--a\r\nContent-Type: text/plain\r\n\r\nSigned\r\n--a\r\nContent-Type: application/pkcs7-signature; name=smime.p7s\r\n\r\nx\r\n--a--";
    let file = add(Writer::new(), "", 32, &[(0x001a, "IPM.Note.SMIME.MultipartSigned")], &[]);
    let file = add(file, "__attach_version1.0_#00000000/", 8, &[(0x3707, "SMIME.p7m")], &[]);
    with(file.stream("__attach_version1.0_#00000000/__substg1.0_37010102", inside).finish(), |message| {
        assert_eq!((message.text.as_deref(), message.attachments[0].name.as_str()), (Some("Signed"), "smime.p7s"));
    });
}

#[test]
fn other_office_files_are_refused() {
    let error = |name: &str| Mailbox::open(Writer::new().stream(name, b"x").finish()).err().unwrap();
    assert!(error("Workbook").starts_with("[unsupported]"));
    assert!(error("Something").starts_with("[damaged]"));
}

/// An attribute of a `winmail.dat`.
fn attribute(level: u8, id: u32, data: &[u8]) -> Vec<u8> {
    [&[level], &id.to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), data, &[0, 0]].concat()
}

fn property(kind: u16, tag: u16, value: &[u8]) -> Vec<u8> {
    let mut out = [kind.to_le_bytes(), tag.to_le_bytes()].concat();
    if matches!(kind, 0x1f | 0x1e | 0x102 | 0x0d) {
        out.extend(1u32.to_le_bytes());
        out.extend((value.len() as u32).to_le_bytes());
    }
    out.extend(value);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

fn properties(list: &[Vec<u8>]) -> Vec<u8> {
    [&(list.len() as u32).to_le_bytes()[..], &list.concat()].concat()
}

fn winmail() -> Vec<u8> {
    let named = |id: u16, value: &[u8]| [&[0x0b, 0][..], &id.to_le_bytes(), &[0; 16], &0u32.to_le_bytes(), &0x8554u32.to_le_bytes(), value].concat();
    let message = properties(&[
        property(0x1f, 0x0037, &wide("Real subject\0")),
        named(0x8001, &[1, 0, 0, 0]),
        property(0x40, 0x0039, &FILE_TIME.to_le_bytes()),
        property(0x102, 0x1013, b"<p>Hi <img src=cid:a@b></p>"),
    ]);
    let file = properties(&[property(0x1f, 0x3707, &wide("long name.png\0")), property(0x1f, 0x3712, &wide("a@b\0"))]);
    [
        vec![0x78, 0x9f, 0x3e, 0x22, 1, 0],
        attribute(1, 0x0006_9007, &[0xe4, 4, 0, 0, 0, 0, 0, 0]),
        attribute(1, 0x0001_8004, b"Subject\0"),
        attribute(1, 0x0006_9003, &message),
        attribute(2, 0x0006_9002, &[0; 14]),
        attribute(2, 0x0001_8010, b"LONGNA~1.PNG\0"),
        attribute(2, 0x0006_800f, PNG),
        attribute(2, 0x0006_9005, &file),
        attribute(2, 0x0006_9002, &[0; 14]),
        attribute(2, 0x0001_8010, b"caf\xe9.txt\0"),
        attribute(2, 0x0006_800f, b"hello"),
    ]
    .concat()
}

#[test]
fn a_winmail_dat_on_its_own() {
    with(winmail(), |message| {
        assert_eq!((message.subject.as_str(), message.date), ("Real subject", Some(TIME)));
        assert!(message.html.as_deref().unwrap().contains("data:image/png"));
        let names: Vec<_> = message.attachments.iter().map(|a| (a.name.as_str(), a.size(), a.shown)).collect();
        assert_eq!(names, [("long name.png", 8, true), ("café.txt", 5, false)]);
    });
}

#[test]
fn a_winmail_dat_in_a_message_gives_its_files() {
    let mut mail = b"Subject: x\nContent-Type: multipart/mixed; boundary=a\n\n--a\nContent-Type: text/plain\n\nplain\n--a\nContent-Type: application/ms-tnef; name=winmail.dat\n\n".to_vec();
    mail.extend(winmail());
    mail.extend(b"\n--a--");
    with(mail, |message| {
        assert_eq!(message.subject, "x");
        assert!(message.html.as_deref().unwrap().contains("plain") && message.html.as_deref().unwrap().contains("Hi"));
        assert_eq!(message.attachments.len(), 2);
    });
}

#[test]
fn random_damage_never_panics() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    for file in [sample().finish(), winmail()] {
        for _ in 0..3000 {
            let mut damaged = file.clone();
            for _ in 0..1 + random() % 10 {
                let at = random() % damaged.len();
                damaged[at] = if random() % 4 == 0 { 0xff } else { random() as u8 };
            }
            if random() % 3 == 0 {
                damaged.truncate(random() % damaged.len());
            }
            if let Ok(mut mailbox) = Mailbox::open(damaged) {
                mailbox.message(0).attachments.iter().for_each(|a| drop(a.content.read()));
            }
        }
    }
}

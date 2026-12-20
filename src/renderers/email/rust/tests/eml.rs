//! Whole messages as they travel, the well-made and the others.

use uniview_email::{Mailbox, Message};

fn with<T>(data: impl AsRef<[u8]>, check: impl FnOnce(&Message) -> T) -> T {
    let mut mailbox = Mailbox::open(data.as_ref().to_vec()).unwrap();
    check(mailbox.message(0))
}

fn names(message: &Message) -> Vec<(&str, &str, usize, bool)> {
    message.attachments.iter().map(|a| (a.name.as_str(), a.mime.as_str(), a.size(), a.shown)).collect()
}

fn html(message: &Message) -> &str {
    message.html.as_deref().unwrap_or("")
}

fn text(message: &Message) -> &str {
    message.text.as_deref().unwrap_or("")
}

const PNG: &str = "iVBORw0KGgo=";

#[test]
fn a_usual_message() {
    let mail = format!(
        "From: \"Field Team\" <field@example.com>\r\nTo: office@example.com, =?utf-8?Q?J=C3=BCrgen?= <j@example.com>\r\n\
         Cc: Boss <boss@example.com>\r\nReply-To: answers@example.com\r\nSubject: =?utf-8?B?V29jaGU=?= 50\r\n\
         Date: Fri, 11 Dec 2026 16:30:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n\
         This is a multi-part message.\r\n--mix\r\nContent-Type: multipart/related; boundary=rel\r\n\r\n\
         --rel\r\nContent-Type: multipart/alternative; boundary=alt\r\n\r\n\
         --alt\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nGr=C3=BC=C3=9Fe\r\n\
         --alt\r\nContent-Type: text/html; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p>Gr=FC=DFe <img src=3D\"cid:logo@x\"></p>\r\n\
         --alt--\r\n--rel\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <logo@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n{PNG}\r\n--rel--\r\n\
         --mix\r\nContent-Type: text/csv; name=\"orders.csv\"\r\nContent-Disposition: attachment; filename=\"orders.csv\"\r\n\r\na;b\r\n1;2\r\n--mix--\r\n"
    );
    with(mail, |message| {
        assert_eq!(message.subject, "Woche 50");
        assert_eq!(message.from[0].name, "Field Team");
        assert_eq!(message.to[1].name, "Jürgen");
        assert_eq!(message.cc[0].address, "boss@example.com");
        assert_eq!(message.reply_to[0].address, "answers@example.com");
        assert_eq!(message.date, Some(1_797_006_600_000.0));
        assert_eq!(text(message).trim(), "Grüße");
        assert_eq!(html(message).trim(), format!("<p>Grüße <img src=\"data:image/png;base64,{PNG}\"></p>"));
        assert_eq!(names(message), [("logo.png", "image/png", 8, true), ("orders.csv", "text/csv", 8, false)]);
        assert_eq!(message.attachments[1].content.read(), b"a;b\r\n1;2");
    });
}

#[test]
fn a_message_without_parts() {
    with("Subject: hi\n\nOne\nTwo\n", |message| assert_eq!(text(message), "One\nTwo\n"));
    with("Subject: hi\nContent-Type: text/html\n\n<b>x</b>", |message| assert_eq!(html(message), "<b>x</b>"));
    with("Subject: hi", |message| assert!(message.text.is_none() && message.html.is_none()));
    // The mail is only a file.
    let mail = "Subject: Scan\nContent-Type: application/pdf; name=scan.pdf\nContent-Transfer-Encoding: base64\n\nJVBERg==";
    with(mail, |message| assert_eq!(names(message), [("scan.pdf", "application/pdf", 4, false)]));
}

#[test]
fn character_sets() {
    let body = |charset: &str, bytes: &[u8]| {
        let head = format!("Subject: x\nContent-Type: text/plain; charset={charset}\n\n");
        with([head.as_bytes(), bytes].concat(), |message| text(message).to_owned())
    };
    assert_eq!(body("iso-2022-jp", b"\x1b$B$3$s$K$A$O\x1b(B!"), "こんにちは!");
    assert_eq!(body("gb18030", b"\xc4\xe3\xba\xc3 \x81\x30\x81\x30"), "你好 \u{80}");
    assert_eq!(body("\"windows-1251\"", b"\xcf\xf0\xe8\xe2\xe5\xf2"), "Привет");
    assert_eq!(body("ks_c_5601-1987", b"\xb0\xa1"), "가");
    assert_eq!(body("Big5", b"\xa7\xda"), "我");
    assert_eq!(body("koi8-r", b"\xf0"), "П");
    assert_eq!(body("UTF-7", b"a+AOk-"), "aé");
    assert_eq!(body("iso-8859-15", b"\xa4"), "€");
    assert_eq!(body("no-such-set", "é".as_bytes()), "é");
    assert_eq!(body("utf-8", b"caf\xe9"), "café");
    let page = "Subject: x\nContent-Type: text/html\n\n<meta charset=windows-1251><p>".as_bytes();
    with([page, b"\xcf"].concat(), |message| assert!(html(message).ends_with("<p>П")));
    // Headers without any encoding, in the set of the sender's computer.
    with(b"Subject: caf\xe9\n\nx", |message| assert_eq!(message.subject, "café"));
}

#[test]
fn messages_inside_messages() {
    let mail = "Subject: Fwd\nContent-Type: multipart/mixed; boundary=a\n\n--a\n\nsee below\n--a\nContent-Type: message/rfc822\n\n\
                Subject: Plans/2026\nFrom: x@example.com\n\ninner\n--a--";
    with(mail, |message| {
        assert_eq!(names(message), [("Plans-2026.eml", "message/rfc822", 46, false)]);
        let inside = message.attachments[0].content.read();
        with(inside, |inner| assert_eq!((inner.subject.as_str(), text(inner)), ("Plans/2026", "inner")));
    });
    // In a digest, every part is a message unless it says otherwise.
    let mail = "Subject: Digest\nContent-Type: multipart/digest; boundary=a\n\n--a\n\nSubject: one\n\n1\n--a\n\nSubject: two\n\n2\n--a--";
    with(mail, |message| assert_eq!(names(message).iter().map(|n| n.0).collect::<Vec<_>>(), ["one.eml", "two.eml"]));
}

#[test]
fn pictures_between_the_text_stay_there() {
    let mail = format!(
        "Subject: Trip\nContent-Type: multipart/mixed; boundary=a\n\n--a\nContent-Type: text/plain\n\nBefore <b>\n--a\n\
         Content-Type: image/png; name=p.png\nContent-Disposition: inline; filename=p.png\nContent-Transfer-Encoding: base64\n\n{PNG}\n\
         --a\nContent-Type: text/plain\n\nAfter\n--a--"
    );
    with(mail, |message| {
        let html = html(message);
        let at = |word: &str| html.find(word).unwrap_or_else(|| panic!("{word} in {html}"));
        assert!(at("Before &lt;b&gt;") < at("data:image/png") && at("data:image/png") < at("After"));
        assert_eq!(text(message), "Before <b>\n\nAfter");
        assert!(message.attachments[0].shown);
    });
}

#[test]
fn several_texts_are_put_below_each_other() {
    let mail = "Subject: x\nContent-Type: multipart/mixed; boundary=a\n\n--a\nContent-Type: text/html\n\n<html><body>One</body></html>\n\
                --a\nContent-Type: text/plain\n\nA list <footer>\n--a--";
    with(mail, |message| {
        assert_eq!(html(message), "<html><body>One<div style=\"white-space:pre-wrap\">A list &lt;footer&gt;</div></body></html>");
    });
    let mail = "Subject: x\nContent-Type: multipart/mixed; boundary=a\n\n--a\n\nOne\n--a\n\nTwo\n--a\nContent-Type: text/plain; name=notes.txt\n\
                Content-Disposition: attachment\n\nThree\n--a--";
    with(mail, |message| {
        assert_eq!(text(message), "One\n\nTwo");
        assert_eq!(names(message), [("notes.txt", "text/plain", 5, false)]);
    });
}

#[test]
fn an_empty_page_does_not_hide_the_text() {
    let mail = "Subject: x\nContent-Type: multipart/alternative; boundary=a\n\n--a\n\nThe text\n--a\nContent-Type: text/html\n\n<html><body><br></body></html>\n--a--";
    with(mail, |message| assert_eq!((message.html.is_none(), text(message)), (true, "The text")));
}

#[test]
fn parts_that_break_the_rules() {
    // The boundary of the header is not the one in use.
    let mail = "Subject: x\nContent-Type: multipart/mixed; boundary=wrong\n\n--right\nContent-Type: text/plain\n\nHello\n--right--";
    with(mail, |message| assert_eq!(text(message), "Hello"));
    // Cut off in the middle of an attachment.
    let mail = "Subject: x\nContent-Type: multipart/mixed; boundary=a\n\n--a\n\nHello\n--a\nContent-Type: application/zip; name=a.zip\nContent-Transfer-Encoding: base64\n\nUEsDB";
    with(mail, |message| assert_eq!((text(message), names(message)[0].2), ("Hello", 3)));
    // Nothing that looks like a part.
    with("Subject: x\nContent-Type: multipart/mixed; boundary=a\n\nonly text", |message| assert_eq!(text(message), "only text"));
    // All of it encoded, boundaries too: "--a\n\nhi\n--a--".
    let mail = "Subject: x\nContent-Type: multipart/mixed; boundary=a\nContent-Transfer-Encoding: base64\n\nLS1hCgpoaQotLWEtLQ==";
    with(mail, |message| assert_eq!(text(message), "hi"));
    // Line ends of an old Mac, and a blank line and an mbox line in front.
    with("Subject: x\r\rone\rtwo", |message| assert_eq!(text(message), "one\ntwo"));
    with("\r\n\r\nFrom a@x Fri Dec 11 16:30:00 2026\r\nSubject: x\r\n\r\nhi", |message| assert_eq!(message.subject, "x"));
    // Saved as UTF-16 by an editor.
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("Subject: é\n\nx".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    with(wide, |message| assert_eq!(message.subject, "é"));
}

#[test]
fn parts_in_parts_without_end() {
    let mut mail = String::from("Subject: deep\n");
    for i in 0..500 {
        mail.push_str(&format!("Content-Type: multipart/mixed; boundary=b{i}\n\n--b{i}\n"));
    }
    mail.push_str("\nbottom");
    with(mail, |message| assert_eq!(message.subject, "deep"));
    let many = format!("Subject: many\nContent-Type: multipart/mixed; boundary=a\n\n{}", "--a\nContent-Type: x/y\n\n1\n".repeat(30_000));
    with(many, |message| assert!(message.attachments.len() <= 10_000));
}

#[test]
fn old_ways_to_attach_a_file() {
    let mail = "Subject: x\n\nHere it is\nbegin 644 cat.txt\n#0V%T\n`\nend\nBye";
    with(mail, |message| {
        assert_eq!(text(message), "Here it is\nBye");
        assert_eq!(names(message), [("cat.txt", "text/plain", 3, false)]);
        assert_eq!(message.attachments[0].content.read(), b"Cat");
    });
}

#[test]
fn signed_and_encrypted_messages() {
    let mail = "Subject: x\nContent-Type: multipart/signed; boundary=a; micalg=sha1\n\n--a\nContent-Type: text/plain\n\nSigned text\n--a\n\
                Content-Type: application/pkcs7-signature; name=smime.p7s\nContent-Transfer-Encoding: base64\n\nMII=\n--a--";
    with(mail, |message| assert_eq!((text(message), names(message)[0].0), ("Signed text", "smime.p7s")));
    // signedData around "Content-Type: text/plain\n\nhi", and envelopedData.
    let signed = "MEgGCSqGSIb3DQEHAqA7MDkCAQExADAyBgkqhkiG9w0BBwGgJQQjQ29udGVudC1UeXBlOiB0ZXh0L3BsYWluCgpoaSB0aGVyZQ==";
    let mail = |body: &str| format!("Subject: x\nContent-Type: application/pkcs7-mime; name=smime.p7m\nContent-Transfer-Encoding: base64\n\n{body}");
    with(mail(signed), |message| assert_eq!((text(message), message.attachments.len()), ("hi there", 0)));
    with(mail("MA0GCSqGSIb3DQEHA6AA"), |message| {
        assert!(message.notes[0].contains("encrypted"));
        assert_eq!(names(message)[0].0, "smime.p7m");
    });
}

#[test]
fn a_mailbox_with_many_messages() {
    let data = "From a@x Fri Dec 11 16:30:00 2026\nSubject: one\n\nFrom here on\n>From there\n\nFrom b@x Fri Dec 11 17:30:00 2026\nSubject: two\n\n2\n\n\
                From c@x Fri Dec 11 18:30:00 2026\nSubject: three\n\n3\n";
    let mut mailbox = Mailbox::open(data.into()).unwrap();
    assert_eq!(mailbox.count(), 3);
    assert_eq!(mailbox.message(2).subject, "three");
    assert_eq!(text(mailbox.message(0)), "From here on\nFrom there\n\n");
    assert_eq!(mailbox.message(1).subject, "two");
    assert_eq!(mailbox.message(99).subject, "two");
}

#[test]
fn a_message_of_apple_mail() {
    let mail = "Subject: x\n\nhi\n";
    let data = format!("{}      \n{mail}<?xml version=\"1.0\"?><plist></plist>", mail.len());
    with(data, |message| assert_eq!((message.subject.as_str(), text(message)), ("x", "hi\n")));
}

#[test]
fn files_that_are_no_mail_are_refused() {
    let error = |data: &[u8]| Mailbox::open(data.to_vec()).err().unwrap();
    assert!(error(b"").starts_with("[empty]"));
    assert!(error(b"  \r\n ").starts_with("[empty]"));
    assert!(error(b"%PDF-1.7\n1 0 obj").starts_with("[damaged]"));
    assert!(error(b"Just some words\nand more").starts_with("[damaged]"));
    assert!(error(&[0; 5000]).starts_with("[damaged]"));
    assert!(error(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1").starts_with("[damaged]"));
}

/// A message that uses everything, cut and damaged in thousands of ways.
#[test]
fn random_damage_never_panics() {
    let mail = format!(
        "Received: by x; Fri, 11 Dec 2026 16:30:00 +0000\r\nFrom: \"A, B\" <a@x.com> (c)\r\nTo: Team: =?utf-8?Q?=C3=A9?= <b@x>, c@x;\r\nSubject: =?iso-2022-jp?B?GyRCJDMbKEI=?=\r\n\
         Content-Type: multipart/mixed; boundary=\"a\"; x*0*=utf-8''%41; x*1=b\r\n\r\n--a\r\nContent-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n\r\n<body style=3D\"background:url(cid:p)\"><img src=3Dcid:p>=\r\n</body>\r\n--b\r\nContent-ID: <p>\r\nContent-Type: image/png\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{PNG}\r\n--b--\r\n--a\r\nContent-Type: text/plain; format=flowed; delsp=yes\r\n\r\n> a \r\n> b\r\nbegin 644 x\r\n#0V%T\r\n`\r\nend\r\n\
         --a\r\nContent-Type: application/pkcs7-mime\r\nContent-Transfer-Encoding: base64\r\n\r\nMEgGCSqGSIb3DQEHAqA7MDkCAQExADAyBgkqhkiG9w0BBwGgJQQjQ29udGVudC1UeXBlOiB0ZXh0L3BsYWluCgpoaSB0aGVyZQ==\r\n--a--\r\n"
    );
    for length in 0..mail.len() {
        if let Ok(mut mailbox) = Mailbox::open(mail.as_bytes()[..length].to_vec()) {
            mailbox.message(0).attachments.iter().for_each(|a| assert_eq!(a.content.read().len(), a.size(), "cut at {length}"));
        }
    }
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    let letters = b"\r\n-=?;:\"'<>()*%\\ \0\xff a&{}";
    for _ in 0..6000 {
        let mut damaged = mail.clone().into_bytes();
        for _ in 0..1 + random() % 10 {
            let at = random() % damaged.len();
            match random() % 3 {
                0 => damaged[at] = letters[random() % letters.len()],
                1 => damaged[at] = random() as u8,
                _ => drop(damaged.drain(at..(at + random() % 40).min(damaged.len()))),
            }
            if damaged.is_empty() {
                break;
            }
        }
        if let Ok(mut mailbox) = Mailbox::open(damaged) {
            mailbox.message(0).attachments.iter().for_each(|a| drop(a.content.read()));
        }
    }
}

/// Programs that do not mark such lines are common, so a sentence has to be told from a start.
#[test]
fn a_sentence_does_not_start_a_message() {
    let first = "From a@x Fri Dec 11 16:30:00 2026\nSubject: one\n\nHello\n\nFrom there we walk, at 10:30\nPlace: the gate\n\nBye\n\n";
    let mut mailbox = Mailbox::open(format!("{first}From MAILER-DAEMON Sat Dec 12 08:00:00 2026\nSubject: two\n\n2\n").into()).unwrap();
    assert_eq!(mailbox.count(), 2);
    assert_eq!(text(mailbox.message(0)), "Hello\n\nFrom there we walk, at 10:30\nPlace: the gate\n\nBye\n\n");
}

/// The mail of a few years is more than 10,000 messages.
#[test]
fn a_large_mailbox_is_read_to_its_end() {
    let data: String = (0..25_000).map(|i| format!("From - Fri Dec 11 16:30:00 2026\nSubject: {i}\n\n{i}\n\n")).collect();
    let mut mailbox = Mailbox::open(data.into()).unwrap();
    assert_eq!(mailbox.count(), 25_000);
    assert_eq!(mailbox.message(24_999).subject, "24999");
}

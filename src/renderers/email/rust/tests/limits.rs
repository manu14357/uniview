//! Files made to keep the engine busy for hours: each is small, and each is read at once.

use std::sync::mpsc::channel;
use std::time::Duration;

use uniview_cfb::Writer;
use uniview_email::{convert_rtf, describe, Mailbox};

/// Read a file on a thread of its own, so that one that never ends fails the test instead of holding it up.
fn in_time(name: &'static str, read: impl FnOnce() + Send + 'static) -> Result<(), &'static str> {
    let (done, wait) = channel();
    std::thread::spawn(move || {
        read();
        let _ = done.send(());
    });
    wait.recv_timeout(Duration::from_secs(20)).map_err(|_| name)
}

fn open(data: Vec<u8>) {
    if let Ok(mut mailbox) = Mailbox::open(data) {
        describe(mailbox.message(0));
    }
}

fn mail(head: &str, body: &str) -> Vec<u8> {
    format!("Subject: x\n{head}\n\n{body}").into_bytes()
}

fn tnef(id: u32, count: usize) -> Vec<u8> {
    let property = [&1u32.to_le_bytes()[..], &[3, 0, 1, 0x30, 1, 0, 0, 0]].concat();
    let attribute = [&[1][..], &id.to_le_bytes(), &(property.len() as u32).to_le_bytes(), &property, &[0, 0]].concat();
    [&[0x78, 0x9f, 0x3e, 0x22, 1, 0][..], &attribute.repeat(count)].concat()
}

#[test]
fn hostile_files_are_read_in_time() {
    let mut late = Vec::new();
    let mut check = |name, read: Box<dyn FnOnce() + Send>| late.extend(in_time(name, read).err());
    let html = "Content-Type: text/html";
    check("encoded words", Box::new(move || open(mail(&format!("From: {}", "=?a b?q?=ff".repeat(60_000)), ""))));
    check("words cut off", Box::new(move || open(mail(&format!("To: {}", "=?utf-8?q?".repeat(100_000)), ""))));
    check("blank page", Box::new(move || open(mail(html, &"<b> ".repeat(300_000)))));
    check("blank page 2", Box::new(move || open(mail(html, &"<style>".repeat(400_000)))));
    check("uu files", Box::new(move || open(mail("X: y", &format!("{}{}", "word word\n".repeat(400_000), "begin 644 a\nend\n".repeat(9_000))))));
    check("uu starts", Box::new(move || open(mail("X: y", &"begin 644 a\n`\n".repeat(300_000)))));
    check("enriched", Box::new(move || open(mail("Content-Type: text/enriched", &"<param>".repeat(300_000)))));
    check("pictures", Box::new(move || {
        let parts = "--a\nContent-ID: <x>\nContent-Type: image/png\n\n\n".repeat(9_000);
        open(mail("Content-Type: multipart/related; boundary=a", &format!("--a\n{html}\n\n{}\n{parts}--a--", "<img src=a>".repeat(200_000))));
    }));
    check("parts", Box::new(move || {
        let deep: String = (0..24).map(|i| format!("--{i}\nContent-Type: multipart/mixed; boundary={}\n\n", i + 1)).collect();
        open(mail("Content-Type: multipart/mixed; boundary=0", &(deep + &"--24\n\n\n".repeat(300_000))));
    }));
    check("addresses", Box::new(move || open(mail(&format!("To: {}", "\"a<(".repeat(300_000)), ""))));
    check("header lines", Box::new(move || open(mail(&"To: a@b\n".repeat(400_000), ""))));
    check("parameters", Box::new(move || open(mail(&format!("Content-Type: text/plain{}", "; name*1*=a".repeat(400_000)), "x"))));
    check("flowed", Box::new(move || open(mail("Content-Type: text/plain; format=flowed", &"> \n".repeat(900_000)))));
    check("mailbox", Box::new(move || open("From a@b Fri Dec 11 16:30:00 2026\nA: b\n\n".repeat(100_000).into_bytes())));
    check("tnef message", Box::new(move || open(tnef(0x0006_9003, 250_000))));
    check("tnef file", Box::new(move || open(tnef(0x0006_9005, 250_000))));
    check("msg names", Box::new(move || {
        let names: Vec<u8> = (0..120_000u32).flat_map(|i| [&[8, 0x82, 0, 0, 0, 0][..], &((i % 0x7fff) as u16).to_le_bytes()].concat()).collect();
        let table = [&[0; 32][..], &[3, 0, 1, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].repeat(200_000)].concat();
        open(Writer::new().stream("__nameid_version1.0/__substg1.0_00030102", &names).stream("__properties_version1.0", &table).finish());
    }));
    let rtf = |text: String| Box::new(move || drop(convert_rtf(text.as_bytes())));
    let fonts: String = (0..4096).map(|i| format!("{{\\f{i} A;}}")).collect();
    check("rtf fonts", rtf(format!("{{\\rtf1{{\\fonttbl{fonts}}}{}}}", "\\f4095 a\\f4094 b".repeat(100_000))));
    check("rtf cells", rtf(format!("{{\\rtf1\\li1\\ri1\\fi1\\sb1\\sa1\\intbl {}}}", "\\cell".repeat(300_000))));
    check("rtf rows", rtf(format!("{{\\rtf1 {}}}", "\\cell\\row".repeat(100_000))));
    check("rtf units", rtf(format!("{{\\rtf1 {}}}", "\\u-10179".repeat(200_000))));
    check("rtf groups", rtf(format!("{{\\rtf1 {}}}", "{\\f1\\b x}".repeat(100_000))));
    assert!(late.is_empty(), "never read: {late:?}");
}

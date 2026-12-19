use uniview_opc::testing::{Random, Zip};
use uniview_opc::Package;

use super::*;
use crate::list::describe;
use crate::media::PictureKind;

/// The bytes of 32-bit numbers.
fn words(words: &[i32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// An EMF file of 100 by 50 pixels, one device unit each.
fn emf(commands: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let frame = [0, 0, 2646, 1323]; // hundredths of a millimetre
    let mut head = words(&[0, 0, 100, 50]);
    head.extend(words(&frame));
    head.extend(words(&[emf::SIGNATURE as i32, 0x10000, 0, 0, 0, 0, 0, 0, 960, 960, 254, 254]));
    let first = (1, head);
    let all = std::iter::once(&first).chain(commands).flat_map(|(kind, content)| {
        let mut record = [kind.to_le_bytes(), (content.len() as u32 + 8).to_le_bytes()].concat();
        record.extend(content);
        record
    });
    all.collect()
}

fn wmf(commands: &[(u16, Vec<i16>)]) -> Vec<u8> {
    let placed: [i16; 11] = [0xCDD7u16 as i16, 0x9AC6u16 as i16, 0, 0, 0, 1000, 500, 960, 0, 0, 0];
    let mut file: Vec<i16> = placed.to_vec();
    file.extend([1, 9, 0x300, 0, 0, 0, 0, 0, 0]);
    for (kind, content) in commands {
        file.extend([content.len() as i16 + 3, 0, *kind as i16]);
        file.extend(content);
    }
    file.extend([3, 0, 0]);
    file.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn drawn(file: &[u8]) -> Vec<String> {
    describe(&Metafile::read(file, &Media::default()).expect("a drawing").list.finish())
}

#[test]
fn shapes_take_the_pen_and_brush_that_are_selected() {
    let file = emf(&[
        (39, words(&[1, 0, 0x0000FF, 0])),         // a red brush
        (38, words(&[2, 0, 3, 0, 0xFF0000])),      // a blue pen, 3 wide
        (37, words(&[1])),
        (37, words(&[2])),
        (43, words(&[10, 10, 30, 20])),
        (37, words(&[0x8000_0005u32 as i32])), // no brush
        (37, words(&[0x8000_0008u32 as i32])), // no pen
        (43, words(&[0, 0, 9, 9])),
        (40, words(&[1])),
    ]);
    let read = Metafile::read(&file, &Media::default()).unwrap();
    assert!((read.width - 100.0).abs() < 0.1 && (read.height - 50.0).abs() < 0.1);
    let lines = drawn(&file);
    assert_eq!(lines.iter().filter(|line| line.starts_with("fill ")).collect::<Vec<_>>(), ["fill ff0000ff"]);
    assert_eq!(lines.iter().filter(|line| line.starts_with("stroke ")).collect::<Vec<_>>(), ["stroke 3"]);
}

#[test]
fn text_stands_where_its_letters_should() {
    let mut text = words(&[0, 0, 0, 0, 1, 0, 0, 20, 30, 2, 76, 0, 0, 0, 0, 0, 80]);
    text.extend([b'H', 0, b'i', 0]);
    text.extend(words(&[12, 5]));
    let lines = drawn(&emf(&[(18, words(&[1])), (22, words(&[24])), (84, text)]));
    let line = lines.iter().find(|line| line.starts_with("text ")).unwrap_or_else(|| panic!("{lines:?}"));
    let numbers: Vec<f32> = line.rsplit(' ').take(4).map(|n| n.parse().unwrap()).collect();
    assert!(line.starts_with("text \"Hi\""), "{line}");
    assert!((numbers[2] - 20.0).abs() < 0.1 && (numbers[1] - 30.0).abs() < 0.1 && (numbers[0] - 17.0).abs() < 0.1, "{line}");
}

#[test]
fn saved_states_come_back() {
    let red = words(&[1, 0, 0x0000FF, 0]);
    let square = || (43, words(&[0, 0, 5, 5]));
    let lines = drawn(&emf(&[(39, red), (33, vec![]), (37, words(&[1])), square(), (34, words(&[-1])), square(), (34, words(&[-7]))]));
    let fills: Vec<_> = lines.iter().filter(|line| line.starts_with("fill ")).collect();
    assert_eq!(fills, ["fill ff0000ff", "fill ffffffff"]);
}

#[test]
fn clips_are_closed_again() {
    let square = || (43, words(&[0, 0, 5, 5]));
    let lines = drawn(&emf(&[(30, words(&[0, 0, 50, 50])), square(), (75, words(&[0, 5])), square()]));
    let count = |what: &str| lines.iter().filter(|line| *line == what).count();
    assert_eq!((count("save"), count("restore"), count("clip")), (1, 1, 1), "{lines:?}");
}

#[test]
fn old_files_have_their_window_and_low_numbers_first() {
    let file = wmf(&[
        (0x02FC, vec![0, 0x00FF, 0, 0]), // a red brush, number 0
        (0x02FA, vec![5, 0, 0, 0, 0]),   // no pen, number 1
        (0x012D, vec![0]),
        (0x012D, vec![1]),
        (0x041B, vec![500, 1000, 0, 0]),
        (0x01F0, vec![0]),
        (0x02FC, vec![0, 0, 0x00FF, 0]), // a blue one takes the free number
        (0x012D, vec![0]),
        (0x0324, vec![3, 0, 0, 1000, 0, 0, 500]),
        (0x0521, vec![2, i16::from_le_bytes(*b"Hi"), 100, 100]),
    ]);
    let read = Metafile::read(&file, &Media::default()).unwrap();
    assert_eq!((read.width, read.height), (100.0, 50.0));
    let lines = drawn(&file);
    let fills: Vec<_> = lines.iter().filter(|line| line.starts_with("fill ")).collect();
    assert_eq!(fills, ["fill ff0000ff", "fill 0000ffff"]);
    assert!(lines.iter().any(|line| line.starts_with("text \"Hi\"")), "{lines:?}");
}

#[test]
fn bitmaps_become_pictures() {
    let mut head = words(&[40, 2, 1]);
    head.extend([1, 0, 32, 0]);
    head.extend(words(&[0, 8, 0, 0, 0, 0]));
    let pixels = words(&[0x00FF_0000, 0x7F00_7F00]);
    let mut content = words(&[0, 0, 10, 10, 5, 6, 0, 0, 2, 1, 80, 40, 120, 8, 0, 0x00CC_0020, 20, 10]);
    content.extend(&head);
    content.extend(&pixels);
    let media = Media::default();
    let drawing = Metafile::read(&emf(&[(81, content)]), &media).unwrap();
    let number = drawing.list.pictures().next().expect("a picture");
    let file = media.file(None, number).unwrap();
    assert_eq!((file.mime, file.width, file.height), ("image/bmp", 2, 1));
    // The colours under half opacity are made whole again.
    let clear = dib::file(&head, &pixels, true).unwrap();
    assert_eq!(&clear[clear.len() - 4..], [0, 255, 0, 127]);
}

#[test]
fn other_files_and_damaged_ones_do_no_harm() {
    for bytes in [&b""[..], b"\x01\0\0\0", b"GIF89a", &[0xD7, 0xCD, 0xC6, 0x9A], &[0; 200]] {
        assert!(Metafile::read(bytes, &Media::default()).is_none());
    }
    let mut random = Random(0x3E7A);
    let rect = words(&[1, 2, 30, 40, 5, 6, 7, 8, 1, 1, 50, 60, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    let every: Vec<(u32, Vec<u8>)> = (2..120).filter(|kind| *kind != 14).map(|kind| (kind, rect.clone())).collect();
    let every_old: Vec<(u16, Vec<i16>)> = [
        0x0201, 0x0102, 0x0104, 0x0106, 0x0209, 0x020B, 0x020C, 0x020F, 0x0410, 0x0213, 0x0214, 0x0416, 0x0817, 0x081A, 0x0830, 0x0418,
        0x041B, 0x061C, 0x061D, 0x001E, 0x0127, 0x041F, 0x0521, 0x0A32, 0x0324, 0x0325, 0x0538, 0x012C, 0x012D, 0x012E, 0x01F0, 0x02FA,
        0x02FB, 0x02FC, 0x0142, 0x00F7, 0x0940, 0x0B41, 0x0F43, 0x0D33,
    ]
    .into_iter()
    .map(|kind| (kind, vec![3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 40, 0, 2, 0, 1, 0, 1, 32, 7]))
    .collect();
    for file in [emf(&every), wmf(&every_old)] {
        Metafile::read(&file, &Media::default());
        for _ in 0..3000 {
            Metafile::read(&random.damaged(&file), &Media::default());
        }
    }
}

#[test]
fn compressed_files_are_opened_wherever_they_are() {
    let plain = emf(&[(43, words(&[10, 10, 30, 20]))]);
    // Stored without compression, as gzip allows.
    let length = plain.len() as u16;
    let packed = [&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3, 1][..], &length.to_le_bytes(), &(!length).to_le_bytes(), &plain, &[0; 8]].concat();
    let package = Package::open(Zip::default().deflated("a.emz", &packed).finish()).unwrap();
    let media = Media::default();
    assert_eq!(media.info(&package, "a.emz").kind, PictureKind::Emf);
    let (part, loose) = (media.part("a.emz"), media.bytes(packed));
    assert_eq!(media.metafile(Some(&package), part).unwrap().width, media.metafile(None, loose).unwrap().width);
    // A part cannot be read without its package.
    let other = Media::default();
    assert!(other.metafile(None, other.part("a.emz")).is_none() && other.metafile(None, 99).is_none());
}

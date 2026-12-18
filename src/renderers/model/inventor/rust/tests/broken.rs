//! Files that break the rules end in a sentence or a smaller scene, not in a
//! panic.

mod support;

use support::*;

fn files() -> Vec<Vec<u8>> {
    let names = [["Ma", "Ba"], ["Mb", "Bb"]];
    [(14, false), (25, false), (30, true)]
        .into_iter()
        .flat_map(|(version, zstd)| {
            let mut part = Segment::new("PmGraphicsSegment", version);
            add_cuboid(&mut part, [1.0, 2.0, 3.0], true);
            part.imported(0, &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[0, 1, 2], &[[0.0, 0.0, 1.0]], &[0, 0, 0]);
            let mut assembly = Segment::new("AmGraphicsSegment", version);
            add_cuboid(&mut assembly, [1.0, 2.0, 3.0], true);
            assembly.placed(1, IDENTITY, [0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
            assembly.placed(2, IDENTITY, [0.0; 6]);
            let mut views = Segment::new("DesignViewSegment", version);
            let hidden = views.add(HIDDEN, [vec![0; 10], numbers(&[1])].concat());
            views.add(VIEW, [vec![0; 10], text("Main"), numbers(&[hidden])].concat());
            let uses = document("Top.iam", "Main", &["Bolt.ipt"], &[(1, 1, 1, ""), (1, 2, 2, "B")]);
            [
                file(&[part.streams(names[0], zstd)], Vec::new()),
                file(&[assembly.streams(names[0], zstd), views.streams(names[1], zstd)], uses),
            ]
        })
        .collect()
}

#[test]
fn survives_files_that_are_cut_short() {
    for file in files() {
        for end in (0..file.len()).step_by(37) {
            let _ = uniview_inventor::read(&file[..end]);
        }
    }
}

#[test]
fn survives_wrong_bytes() {
    for file in files() {
        for at in (0..file.len()).step_by(11) {
            for value in [0, 1, 0x80, 0xff] {
                let mut broken = file.clone();
                broken[at] = value;
                let _ = uniview_inventor::read(&broken);
            }
        }
    }
}

/// Wrong numbers inside the records, which compression would otherwise hide.
#[test]
fn survives_wrong_records() {
    let mut whole = Segment::new("AmGraphicsSegment", 25);
    add_cuboid(&mut whole, [1.0, 2.0, 3.0], true);
    whole.placed(1, IDENTITY, [0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
    let count = whole.len();
    for record in 0..count {
        for at in (0..whole.record(record).len()).step_by(3) {
            for value in [0, 1, 0xff] {
                let mut broken = whole.clone();
                broken.record(record)[at] = value;
                let _ = uniview_inventor::read(&single(&broken));
            }
        }
    }
}

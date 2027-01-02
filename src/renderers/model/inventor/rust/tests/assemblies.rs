//! Assemblies: which files their parts are in and where they are.

mod support;

use support::*;
use uniview_model::Scene;

const FILES: [&str; 3] = ["C:\\Work\\Bolt.ipt", "C:\\Work\\family\\Nut-01.ipt", "C:\\Work\\Frame.iam"];

fn assembly(version: u8, segment: Segment, uses: &[(u32, u32, u32, &str)], hidden: &[&[u32]]) -> Scene {
    let mut views = Segment::new("DesignViewSegment", version);
    let extra = vec![0; if version <= 15 { 4 } else { 0 }];
    let keys = hidden.iter().map(|keys| views.add(HIDDEN, [vec![0; 6], extra.clone(), numbers(keys)].concat())).collect::<Vec<_>>();
    for (name, keys) in [("Other", &[][..]), ("Main", &keys)] {
        views.add(VIEW, [vec![0; 6], extra.clone(), text(name), numbers(keys)].concat());
    }
    let segments = [
        segment.streams(["Ma", "Ba"], false),
        views.streams(["Mb", "Bb"], false),
    ];
    uniview_inventor::read(&file(&segments, document("Top.iam", "Main", &FILES, uses))).unwrap()
}

const SIZE: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 2.0, 3.0];

#[test]
fn places_the_parts() {
    for version in [12, 15, 16, 27] {
        let mut segment = Segment::new("AmGraphicsSegment", version);
        let turned = [[0.0, -1.0, 0.0, 12.5], [1.0, 0.0, 0.0, -1.0], [0.0, 0.0, 1.0, 1.0]];
        let half = 0.5f64.sqrt();
        let tilted = [[half, -half, 0.0, 0.0], [half, half, 0.0, 0.0], [0.0, 0.0, 1.0, 0.25]];
        segment.placed(1, IDENTITY, SIZE);
        segment.placed(2, turned, SIZE);
        segment.placed(4, tilted, SIZE);
        segment.placed(5, IDENTITY, SIZE);
        let uses = [(1, 1, 1, ""), (2, 2, 1, ""), (1, 4, 2, "Long bolt"), (3, 5, 1, "Frame:7")];
        let scene = assembly(version, segment, &uses, &[&[2], &[5, 1]]);

        let parts: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.visible, node.missing.as_deref())).collect();
        let expected = [
            ("Top", true, None),
            ("Bolt:1", true, Some(FILES[0])),
            ("Nut-01:1", false, Some(FILES[1])),
            ("Long bolt:2", true, Some(FILES[0])),
            ("Frame:7", true, Some(FILES[2])),
        ];
        assert_eq!(parts, expected, "version {version}");
        assert_eq!(scene.nodes[1].placement, IDENTITY);
        assert_eq!(scene.nodes[2].placement, [[0.0, -1.0, 0.0, 125.0], [1.0, 0.0, 0.0, -10.0], [0.0, 0.0, 1.0, 10.0]]);
        assert_eq!(scene.nodes[3].placement[2], [0.0, 0.0, 1.0, 2.5]);
        assert_eq!(scene.notes, ["1 part of a subassembly is shown here although this assembly hides it."]);
    }
}

#[test]
fn says_which_parts_are_lost() {
    let mut segment = Segment::new("AmGraphicsSegment", 25);
    segment.placed(1, IDENTITY, SIZE);
    segment.placed(2, IDENTITY, SIZE);
    segment.placed(3, [[1.0, 1.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], SIZE);
    let scene = assembly(25, segment, &[(1, 1, 1, "")], &[]);
    assert_eq!(scene.nodes.len(), 3);
    let expected = ["The place of 1 part cannot be read; the part is not shown.", "The file of 1 part is not known; the part is not shown."];
    assert_eq!(scene.notes, expected);
}

#[test]
fn shows_cut_parts_instead_of_their_files() {
    let moved = [[1.0, 0.0, 0.0, 10.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    let mut segment = Segment::new("AmGraphicsSegment", 25);
    segment.placed(1, IDENTITY, [0.0, 0.0, 0.0, 9.0, 9.0, 9.0]);
    segment.placed(2, moved, SIZE);
    add_cuboid(&mut segment, [1.0, 2.0, 2.5], true);
    add_cuboid(&mut segment, [20.0, 2.0, 2.5], true);
    let scene = assembly(25, segment, &[(1, 1, 1, ""), (2, 2, 1, "")], &[]);
    assert_eq!(scene.nodes[1].missing.as_deref(), Some(FILES[0]));
    let cut = &scene.nodes[2];
    assert_eq!((cut.missing.as_deref(), cut.meshes.len(), cut.placement[0][3]), (None, 1, 100.0));
    assert_eq!(scene.notes, ["1 body of this assembly itself, such as a cut part or a weld, is not shown."]);
}

#[test]
fn says_that_an_assembly_holds_no_parts() {
    let empty = Segment::new("AmGraphicsSegment", 25).streams(["Ma", "Ba"], false);
    let error = uniview_inventor::read(&file(&[empty], document("Top.iam", "Main", &FILES, &[]))).unwrap_err();
    assert_eq!(error.to_string(), "This Inventor assembly holds no parts.");
}

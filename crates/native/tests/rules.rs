use audition_native::{FileProblem, file_problem, index_width, mesh_folder, missing_shapes};
use stave_intent::Intent;

#[test]
fn folders_match_whole_segments_in_any_order() {
    let folders = ["A/Body".into(), "A".into()];
    assert_eq!(mesh_folder("A/Body/p.buf", &folders), "A/Body");
    assert_eq!(mesh_folder("A/Body2/p.buf", &folders), "A");
    assert_eq!(mesh_folder("AA/p.buf", &folders), "");
}

#[test]
fn vertex_length_is_checked_only_with_complete_layout() {
    let layout = Some((4, 12));
    assert_eq!(file_problem(None, layout), Some(FileProblem::Missing));
    assert_eq!(file_problem(Some(0), layout), Some(FileProblem::Empty));
    assert_eq!(file_problem(Some(48), layout), None);
    assert_eq!(file_problem(Some(49), Some((0, 12))), None);
    assert_eq!(file_problem(Some(49), None), None);
    assert_eq!(
        file_problem(Some(49), layout),
        Some(FileProblem::Size {
            bytes: 49,
            vertices: 4,
            stride: 12
        })
    );
    assert_eq!(
        file_problem(Some(u64::from(u32::MAX) * 12), Some((u32::MAX, 12))),
        None
    );
}

#[test]
fn index_formats_have_unambiguous_widths() {
    assert_eq!(index_width("DXGI_FORMAT_R16_UINT"), Some(2));
    assert_eq!(index_width("R32_UINT"), Some(4));
    assert_eq!(index_width("R32_FLOAT"), None);
}

#[test]
fn a_shape_used_by_both_controls_has_one_location() {
    let s = "[option.size]\nchoices=['Off','On']\nOn.shapekeys={Held=0.5,Gone=1.0}\n[slider.size2]\ndrives=[{shapekey='Gone'}]";
    let missing = missing_shapes(&Intent::read(s), ["Held"]);
    assert_eq!(missing.len(), 1);
    assert_eq!(&s[missing["Gone"]..][..3], "1.0");
}

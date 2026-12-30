#[macro_use]
mod headers;

use audition::{Category, Checker, DESCRIPTION, EXPORT, Files, Report, Status, Target};
use std::{cell::RefCell, collections::BTreeMap, io};

const BASE: &str = described!("id='demo'\n");
const MAIN: &str = exported!("[mesh.main]\n");
const PART: &str = "[mesh.main.buffers]\nindex={file='draw.buf',stride=12,format='R32_UINT'}\n[mesh.main.component.4]\nruns=[{piece='Cape',at=[0,3]},{at=[3,3]}]\n";
const STREAMS: &str = "[mesh.main.buffers]\nposition={file='p.buf',stride=12}\nindex={file='i.buf',stride=0,format='DXGI_FORMAT_R16_UINT'}\n";
const DIGEST: &str = "model_digest='1234567890abcdef1234567890abcdef'\n";
struct View<'a> {
    description: &'a str,
    export: &'a str,
    shared: bool,
    calls: RefCell<BTreeMap<String, usize>>,
}
impl<'a> View<'a> {
    fn new(description: &'a str, export: &'a str) -> Self {
        Self {
            description,
            export,
            shared: false,
            calls: RefCell::default(),
        }
    }
    fn check(&self) -> Report {
        Checker::new().check_files(self).unwrap()
    }
}
impl Files for View<'_> {
    fn text(&self, key: &str) -> io::Result<String> {
        Ok(match key {
            DESCRIPTION => self.description,
            EXPORT => self.export,
            _ => panic!(),
        }
        .into())
    }
    fn size(&self, path: &str) -> io::Result<u64> {
        *self.calls.borrow_mut().entry(path.into()).or_default() += 1;
        match path {
            "p.buf" | "A/Body/p.buf" => Ok(48),
            "i.buf" => Ok(6),
            "draw.buf" => Ok(24),
            "empty.glb" => Ok(0),
            "denied.dds" => Err(io::ErrorKind::PermissionDenied.into()),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
    fn figures(&self) -> Option<audition::Figures> {
        self.description
            .contains("# host")
            .then(|| audition::Figures {
                names: vec!["Ice".into(), "Storm".into()],
                forms: vec![],
            })
    }
    fn library_prefix(&self) -> Option<&str> {
        self.shared.then_some("group/mod")
    }
    fn library_size(&self, path: &str) -> io::Result<u64> {
        match path {
            "group/common.dds" | "common.buf" => Ok(12),
            "group/missing.dds" => Err(io::ErrorKind::NotFound.into()),
            _ => panic!("unexpected library read {path}"),
        }
    }
}
fn check(body: &str, export: &str) -> Report {
    View::new(&format!("{BASE}{body}"), &format!("{MAIN}{export}")).check()
}
fn count(r: &Report, code: &str) -> usize {
    r.findings().iter().filter(|f| f.code == code).count()
}

#[test]
fn a_writer_key_is_not_a_saved_model() {
    let body = "[mesh.main]\nmodel='source.glb'\n";
    let key = "model_glb='abcde12345abcde12345abcde1234567'\n";
    let export = format!("model='source.glb'\n{key}{DIGEST}{STREAMS}");
    let report = check(body, &export);
    assert_eq!(report.status(), Status::Passed, "{report:?}");
    assert!(report.findings().is_empty());
    for bad in [
        format!("model_stamp='saved'\n{export}"),
        format!("model_taken='saved'\n{export}"),
        export.replace(DIGEST, "model_digest='malformed'\n"),
        export.replace(key, "model_glb='not-a-key'\n"),
        export.replace(STREAMS, ""),
    ] {
        assert_eq!(count(&check(body, &bad), "FILE001"), 1, "{bad}");
    }
    let unknown = check(body, &export.replace(DIGEST, ""));
    assert_eq!(unknown.status(), Status::Incomplete);
    assert_eq!(count(&unknown, "MODEL001"), 1);
    let broken = check(body, &export.replace("p.buf", "missing.buf"));
    assert_eq!(count(&broken, "FILE001"), 1);
    assert_eq!(broken.findings()[0].path.as_deref(), Some("missing.buf"));
}

#[test]
fn a_deferred_model_requires_matching_mesh_path_digest_and_buffers() {
    let body = "[mesh.main]\nmodel='source.glb'\n";
    let export = format!("model='source.glb'\n{DIGEST}{STREAMS}");
    let r = check(body, &export);
    assert_eq!(r.status(), Status::Passed, "{r:?}");
    for other in [
        export.replace("source.glb", "other.glb"),
        export.replace(DIGEST, "model_digest='x'\n"),
        export.replace(STREAMS, ""),
        format!("model_stamp='s'\n{export}"),
        format!("model_glb='file'\n{export}"),
    ] {
        assert_eq!(count(&check(body, &other), "FILE001"), 1, "{other}");
    }
    let lost = check(body, &export.replace(DIGEST, ""));
    assert_eq!(lost.status(), Status::Incomplete);
    assert_eq!(lost.findings()[0].code, "MODEL001");
    let empty = check(
        &body.replace("source", "empty"),
        &export.replace("source", "empty"),
    );
    assert_eq!(count(&empty, "FILE002"), 1);
    let broken = check(body, &export.replace("p.buf", "missing.buf"));
    assert_eq!(broken.findings()[0].path.as_deref(), Some("missing.buf"));
    let other = check(
        &format!("{body}[mesh.b]\nmodel='source.glb'"),
        &format!("{export}[mesh.b]\n"),
    );
    assert_eq!(count(&other, "FILE001"), 1);
}

#[test]
fn zero_stride_uses_only_a_supported_index_width() {
    assert_eq!(check("", STREAMS).status(), Status::Passed);
    assert_eq!(
        count(&check("", &STREAMS.replace("R16", "R32")), "BUFFER004"),
        1
    );
    for stream in [
        STREAMS.replace("R16_UINT", "R32_FLOAT"),
        STREAMS.replace("index=", "other="),
        STREAMS.replace("stride=0", "stride=-1"),
    ] {
        assert_eq!(count(&check("", &stream), "BUFFER002"), 1);
    }
    let short = check("", &format!("vertices=5\n{STREAMS}"));
    assert_eq!(short.findings()[0].counts.as_ref().unwrap().limit, 60);
    assert_eq!(count(&short, "BUFFER005"), 1);
}

#[test]
fn one_lookup_per_resolved_file_retains_every_reference() {
    let body = format!(
        "{BASE}folders=['A','A/Body']\n[mesh.main]\n[part.coat]\nreplaces=4\ndiffuse='lost.dds'\n[option.color]\nchoices=[0,1]\n1.wear.coat={{normalmap='lost.dds'}}\n[[rule]]\nwhen='color is 1'\nwear.'coat/Cape'={{diffuse='./lost.dds'}}\n"
    );
    let export = format!(
        "{MAIN}vertices=4\n{}[mesh.other]\nvertices=7\n",
        PART.replace(
            "[mesh.main.buffers]",
            "[mesh.main.buffers]\nposition={file='A/Body/p.buf',stride=12}"
        )
    );
    let v = View::new(&body, &export);
    let r = v.check();
    let f = r.findings().iter().find(|f| f.code == "FILE001").unwrap();
    assert_eq!(f.path.as_deref(), Some("A/Body/lost.dds"), "{r:?}");
    assert_eq!(
        f.related.iter().map(|l| l.line).collect::<Vec<_>>(),
        [10, 13],
        "{r:?}"
    );
    assert_eq!(v.calls.borrow()["A/Body/lost.dds"], 1);
    assert_eq!(count(&r, "WEAR001"), 0);
    assert_eq!(count(&r, "RULE001"), 1);
}

#[test]
fn repeated_pass_reads_and_auxiliary_exports_are_checked() {
    let pass = "[[mesh.main.pass]]\nreads={t0={file='map.buf'},t1={slot=1}}\nhlsl='k.hlsl'\n";
    let e = format!(
        "{MAIN}{pass}{pass}[[mesh.main.resource]]\nstart={{file='seed.buf'}}\n[mesh.main.remap.0]\nforward='a.buf'\nreverse='b.buf'\n[mesh.main.shapekeys]\nnames=[]\nstarts='s'\nids='i'\ndeltas='d'\nfrom=['from']\nrecorded=[{{starts='s2',channels='c2',deltas='d2'}}]"
    );
    let v = View::new(BASE, &e);
    let r = v.check();
    assert_eq!(count(&r, "FILE001"), 12, "{r:?}");
    let map = r
        .findings()
        .iter()
        .find(|f| f.path.as_deref() == Some("map.buf"))
        .unwrap();
    assert_eq!((map.location.line, map.related[0].line), (4, 7));
    assert!(v.calls.borrow().values().all(|n| *n == 1));
}

#[test]
fn library_is_opt_in_and_cannot_authorize_escape_or_model_traversal() {
    let d = format!("{BASE}[part.4]\ndiffuse='../common.dds'\nnormalmap='../missing.dds'\n");
    let e = format!(
        "{MAIN}[mesh.main.component.4]\n[[mesh.main.pass]]\nreads={{t0={{file='../../common.buf'}}}}"
    );
    let mut v = View::new(&d, &e);
    assert_eq!(count(&v.check(), "PATH001"), 3);
    v.shared = true;
    let r = v.check();
    assert_eq!(count(&r, "FILE001"), 1, "{r:?}");
    assert!(r.findings()[0].library_relative);
    assert_eq!(r.findings()[0].path.as_deref(), Some("group/missing.dds"));
    let bad =
        format!("{BASE}[mesh.main]\nmodel='../bad.glb'\n[part.4]\ndiffuse='../../../bad.dds'\n");
    let mut v = View::new(&bad, &e);
    v.shared = true;
    assert_eq!(count(&v.check(), "PATH001"), 2);
    assert!(v.calls.borrow().is_empty());
}

#[test]
fn implicit_names_use_the_original_run_index_and_piece_conditions_have_one_owner() {
    let r = check(
        "[option.show]\non.show=['4/Cape','Part 4.001','Ghost']\non.wear.Ghost={diffuse='lost.dds'}\n[piece.'4/Cape']\nwhen='show'\n[piece.'4/*']\n[piece.Missing]\n",
        PART,
    );
    for code in ["PIECE001", "PIECE002", "PIECE003", "WEAR001"] {
        assert_eq!(count(&r, code), 1, "{r:?}");
    }
    assert_eq!(count(&r, "FILE001"), 0);
    assert_eq!(
        r.findings()
            .iter()
            .find(|f| f.code == "PIECE003")
            .unwrap()
            .category,
        Category::Advice
    );
}

#[test]
fn mesh_and_material_mistakes_are_not_repeated_by_export_validation() {
    let r = check(
        "[mesh.mian]\n[material.A]\nlike='B'\n[material.B]\nlike='A'\n[part.4]\nmaterial='Rde'\n",
        PART,
    );
    assert_eq!(count(&r, "REF001"), 2, "{r:?}");
    for code in ["REF002", "REF003", "REF004"] {
        assert_eq!(count(&r, code), 1, "{r:?}")
    }
    assert_eq!(r.findings().len(), 5, "{r:?}");
}

#[test]
fn unavailable_shape_inventory_never_proves_a_shape_absent() {
    let d = "[slider.size]\ndrives=[{shapekey='Gone'}]";
    assert_eq!(
        count(
            &check(d, "[mesh.main.shapekeys]\nnames=['Held']"),
            "SHAPE001"
        ),
        1
    );
    let partial = check(d, "[mesh.main.shapekeys]\nentries=1");
    assert_eq!(count(&partial, "SHAPE001"), 0);
    assert!(partial.skipped().iter().any(|s| s.check == "shapes"));
}

#[test]
fn look_shortcuts_account_for_disjoint_conditions_and_previous_writes() {
    let d = "[option.hair]\nchoices=[0,1]\nkey='Alt+I'\n[option.hat]\nchoices=[0,1]\n[look.a]\nkey='Alt+I'\nhat=1\n[look.b]\nkey='6'\nwhen='hair is 1'\nsteps=[{hair=0}]\n[look.c]\nkey='6'\nwhen='hair is 0'\nhat=1\n";
    assert_eq!(count(&check(d, ""), "BIND001"), 2);
    assert_eq!(
        count(&check(&d.replace("{hair=0}", "{hat=0}"), ""), "BIND001"),
        1
    );
}

#[test]
fn figure_advice_requires_context_and_does_not_fail_compatibility() {
    let d =
        format!("{BASE}game='sample'\nobject='Dancer'\n[option.hat]\nwhen='Figure is not Snow'\n");
    let v = View::new(&d, MAIN);
    let partial = v.check();
    assert!(
        partial.skipped().iter().any(|s| s.check == "references"),
        "{partial:?}"
    );
    let facts = "schema=1\ngame='sample'\nobject='Dancer'\nruntime='demo'\nfigures=['Snow','Base']\n[[forms]]\nid=16777215\nnames=['Base']";
    let r = Checker::new()
        .with_target(Target::from_toml(facts).unwrap())
        .unwrap()
        .check_files(&v)
        .unwrap();
    assert_eq!(r.status(), Status::Passed, "{r:?}");
    assert_eq!(count(&r, "FIGURE001"), 1, "{r:?}");
    assert_eq!(r.findings()[0].category, Category::Advice);
    for bad in [
        facts.replace("16777215", "16777216"),
        facts.replace("'Base'", "'snow'"),
        format!("{facts}\n[[forms]]\nid=16777215\nnames=['Other']"),
    ] {
        assert!(Target::from_toml(&bad).is_err());
    }
}

#[test]
fn an_unresolved_figure_must_not_simplify_a_rule_to_one_choice() {
    let r = check(
        "[option.color]\nchoices=[0,1]\n[[rule]]\nwhen='color is 1 and Figure is not Ice'\nwear.4={diffuse='game'}",
        PART,
    );
    assert_eq!(count(&r, "RULE001"), 0, "{r:?}");
    assert!(r.skipped().iter().any(|s| s.check == "references"));
}

#[test]
fn a_host_can_resolve_the_identity_outside_the_description() {
    let r = check("# host\n[option.hat]\nwhen='Figure is not Ice'", "");
    assert_eq!(count(&r, "FIGURE001"), 1, "{r:?}");
    assert_eq!(r.status(), Status::Passed);
}

#[test]
fn io_errors_and_indirect_inputs_are_never_confirmed_absences() {
    let r = check(
        "[part.4]\ndiffuse='denied.dds'\nnormalmap='neutral'\neffectmask='#00000000'\n",
        PART,
    );
    assert_eq!(count(&r, "FILE001"), 0);
    assert_eq!(r.status(), Status::Incomplete, "{r:?}");
    assert!(r.skipped().iter().any(|s| s.check == "file"));
}

#[test]
fn shared_paths_never_confuse_a_mod_file_with_a_library_file() {
    let d = format!("{BASE}[part.4]\ndiffuse='../missing.dds'\nnormalmap='group/missing.dds'\n");
    let e = format!("{MAIN}{PART}");
    let mut v = View::new(&d, &e);
    v.shared = true;
    let r = v.check();
    assert_eq!(count(&r, "FILE001"), 2);
    assert_eq!(
        r.findings().iter().filter(|f| f.library_relative).count(),
        1
    );
}

#[test]
fn a_named_render_output_is_not_a_missing_texture() {
    let r = check(
        "[render.Layer]\ninto='LayerComposite'\n[part.4]\ndiffuse='LayerComposite'\n",
        PART,
    );
    assert_eq!(count(&r, "FILE001"), 0);
    assert!(!r.skipped().iter().any(|s| s.check == "texture"), "{r:?}");
}

#[test]
fn ambiguous_owner_and_invalid_option_values_do_not_hide_each_other() {
    let r = check(
        "[option.toggle]\ndoes=['textures']\non.wear.Ghost={diffuse='lost.dds'}\n",
        PART,
    );
    assert_eq!(count(&r, "CTRL001"), 1, "{r:?}");
    assert_eq!(count(&r, "WEAR001"), 1);
    assert!(r.skipped().iter().any(|s| s.check == "texture"));
}

#[test]
fn a_parent_material_used_only_by_an_unused_child_is_unreachable() {
    let pair = "[material.base]\nover='own'\n[material.variant]\nlike='base'\n";
    let r = check(pair, PART);
    assert_eq!(count(&r, "REF001"), 2, "{r:?}");
    assert!(r.findings().iter().all(|f| f.category == Category::Advice));
    let live = check(&format!("{pair}[part.4]\nmaterial='variant'"), PART);
    assert!(live.findings().is_empty(), "{live:?}");
}

#[test]
fn a_negated_figure_in_a_material_parameter_has_its_own_location() {
    let d = "# host\n[material.glow]\nparams={x2=[{when='Figure is not Ice',value=1.0},{when='Figure is Ice',value=0.5}]}\n[part.4]\nmaterial='glow'";
    let r = check(d, PART);
    assert_eq!(count(&r, "FIGURE001"), 1, "{r:?}");
    let advice = r.findings().iter().find(|f| f.code == "FIGURE001").unwrap();
    assert_eq!(advice.location.line, 5);
    assert_eq!(advice.category, Category::Advice);
    assert_eq!(r.status(), Status::Passed, "{r:?}");
}

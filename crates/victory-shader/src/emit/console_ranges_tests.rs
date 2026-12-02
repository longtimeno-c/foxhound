//! Tests of the console's ranges (`console_ranges`, after Leila patches 0011
//! and 0013): the switches change the translation only where they are on,
//! what they make validates, and a view that is there reads its size as
//! before.

use super::container::{self, SigElement};
use super::host::View;
use super::size_tests::{FROM_HEAP, SIZES, STORE, TABLE, build};
use super::waterfall_tests::run;
use super::{emit, ir, resource, signature, structure, with_console_ranges};
use crate::dxbc::{Container, FourCC};
use crate::io;
use crate::native::{HwStage, NativeProgram, StageIo};

/// With `VICTORY_NULL_VIEW_SIZE` the size query is another translation, and
/// a texture that is there still reads its own width and height.
#[test]
fn a_present_view_reads_its_size_with_the_null_floor() {
    let words = [TABLE, FROM_HEAP, SIZES, STORE].concat();
    let off = with_console_ranges(false, false, || build(&words, (8, 0))).expect("translates");
    let on = with_console_ranges(true, false, || build(&words, (8, 0))).expect("translates");
    assert_ne!(off.dxil, on.dxil, "the counts are floored at 1");
    let (one, texels) = ([[0.0; 4]; 1], [[0.0; 4]; 15]);
    let views = [View::Texture(1, 1, &one), View::Texture(5, 3, &texels), View::RawUav(2)];
    for (label, got) in run(&on, &views) {
        assert_eq!(got[..2], [5, 3], "{label}");
    }
}

/// A pixel program's float colour is held by `VICTORY_HDR_CLAMP` (another
/// translation, which dxil.dll takes where there is one), and is written as
/// before without it.
#[test]
fn a_pixel_colour_is_held_with_the_hdr_clamp() {
    let translate = |hdr: bool| {
        with_console_ranges(false, hdr, || {
            let words = [
                0x7E00_02F2u32, // v_mov_b32 v0, 1.0
                0xF800_180F,
                0x0000_0000, // exp mrt0, v0, v0, v0, v0 done vm
                0xBF81_0000,
            ];
            let native = NativeProgram {
                stage: HwStage::Ps,
                wave64: false,
                vgprs: 1,
                layout: vec![],
                used: vec![],
                io: StageIo::Ps { inputs: vec![], input_addr: 0, db_shader_control: 0, patches: vec![] },
                code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
            };
            let target = SigElement {
                name: "SV_Target".into(),
                index: 0,
                kind: 16,
                comp: 9,
                interp: 0,
                row: Some(0),
                col: 0,
                cols: 4,
                usage: 15,
                half: false,
            };
            let osg1 = container::signature(&[target], false);
            let bytes = crate::dxbc::build(&[(FourCC::OSG1, &osg1)]);
            let c = Container::parse(&bytes).unwrap();
            assert!(signature(c.part(FourCC::OSG1).unwrap().data).is_ok());
            let p = ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
            let st = structure::structure(&p).unwrap();
            let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
            let io = io::raise(&p, &native).unwrap();
            emit(&c, &native, &p, &st, &io, &res).unwrap().dxil
        })
    };
    let (plain, held) = (translate(false), translate(true));
    assert_ne!(plain, held, "the colour goes through FMax and FMin");
    assert_eq!(plain, translate(false), "off: the translation as before");
    if let Ok(mut v) =
        super::validator::Validator::load(super::validator::Validator::default_path().as_deref())
    {
        v.validate(&mut held.clone()).expect("DXIL validation failed");
    }
}

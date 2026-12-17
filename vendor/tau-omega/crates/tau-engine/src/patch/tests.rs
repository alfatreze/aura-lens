use super::aps_rup::{crc16_ccitt_false, md5_digest};
use super::ppf::preview_ppf;
use super::vcdiff::adler32;
use super::*;
use crc32fast::hash as crc32;

fn encode_bps_vlq(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let x = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(0x80 | x);
            break;
        }
        out.push(x);
        v -= 1;
    }
}

fn encode_vcd_varint(mut v: u64, out: &mut Vec<u8>) {
    let mut stack = [0u8; 10];
    let mut n = 0usize;
    loop {
        stack[n] = (v & 0x7F) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        let b = if i > 0 { stack[i] | 0x80 } else { stack[i] };
        out.push(b);
    }
}

fn encode_rup_vlv(mut v: u64, out: &mut Vec<u8>) {
    if v == 0 {
        out.push(0);
        return;
    }
    let mut buf = Vec::new();
    while v > 0 {
        buf.push((v & 0xFF) as u8);
        v >>= 8;
    }
    out.push(buf.len() as u8);
    out.extend_from_slice(&buf);
}

#[test]
fn ips_literal_rle_truncate_expand_ebp_and_0x454f46_offset() {
    let base = b"ABCDEFGHIJ".to_vec();
    let mut patch = Vec::from(*b"PATCH");
    patch.extend_from_slice(&[0, 0, 1, 0, 2, b'X', b'Y']);
    patch.extend_from_slice(&[0, 0, 4, 0, 0, 0, 3, b'Z']);
    patch.extend_from_slice(b"EOF");
    patch.extend_from_slice(&[0, 0, 8]); // truncate to 8

    let prev = preview_patch(&base, "Game.gb", &patch, "Translation v1.0.ips");
    assert_eq!(prev.format, PatchFormat::Ips);
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(8));
    assert_eq!(prev.suggested_output_name, "Translation v1.0.gb");
    assert_eq!(&apply_patch_bytes(&base, &patch).unwrap(), b"AXYDZZZH");

    // Expand past EOF with zeros + EBP JSON metadata tail
    let mut ebp = Vec::from(*b"PATCH");
    ebp.extend_from_slice(&[0, 0, 12, 0, 2, b'O', b'K']);
    ebp.extend_from_slice(b"EOF{\"patcher\":\"EBP\"}");
    let ebp_prev = preview_patch(&base, "eb.smc", &ebp, "hack.ips");
    assert_eq!(ebp_prev.expected_output_bytes, Some(14));
    let out_ebp = apply_ips(&base, &ebp).unwrap();
    assert_eq!(&out_ebp, b"ABCDEFGHIJ\0\0OK");

    // Legitimate record starting at offset 0x454F46 ("EOF" = 4_542_278)
    let big_base = vec![0u8; 4_542_300];
    let mut tricky = Vec::from(*b"PATCH");
    tricky.extend_from_slice(&[0x45, 0x4F, 0x46, 0x00, 0x04, b'T', b'E', b'S', b'T']);
    tricky.extend_from_slice(b"EOF");
    let tricky_out = apply_ips(&big_base, &tricky).unwrap();
    assert_eq!(&tricky_out[0x454F46..0x454F4A], b"TEST");
}

#[test]
fn ips32_high_offsets_rle_and_eeof_truncate() {
    let base = vec![0u8; 16];
    let mut p = Vec::from(*b"IPS32");
    // Write at 16 MiB + 4 (0x0100_0004)
    p.extend_from_slice(&0x0100_0004u32.to_be_bytes());
    p.extend_from_slice(&3u16.to_be_bytes());
    p.extend_from_slice(b"32!");
    // RLE at 0x0100_0008
    p.extend_from_slice(&0x0100_0008u32.to_be_bytes());
    p.extend_from_slice(&0u16.to_be_bytes());
    p.extend_from_slice(&2u16.to_be_bytes());
    p.push(0xAA);
    p.extend_from_slice(b"EEOF");
    p.extend_from_slice(&0x0100_000Cu32.to_be_bytes());

    let prev = preview_patch(&base, "big.nds", &p, "big.ips");
    assert_eq!(prev.format, PatchFormat::Ips32);
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(0x0100_000C));

    let out = apply_patch_bytes(&base, &p).unwrap();
    assert_eq!(out.len(), 0x0100_000C);
    assert_eq!(&out[0x0100_0004..0x0100_0007], b"32!");
    assert_eq!(&out[0x0100_0008..0x0100_000A], &[0xAA, 0xAA]);
}

#[test]
fn bps_all_actions_overlapping_targetcopy_and_crc_checks() {
    let base = b"0123456789ABCDEF".to_vec(); // 16 bytes
    // Target:
    // - SourceRead(4) -> "0123"
    // - TargetRead(2) -> "XY"
    // - TargetCopy(6, delta=-6 -> tgt_rel=0..6, overlapping periodic pattern "0123XY" wait: 4+2=6;
    //   let's copy 8 bytes starting at tgt_rel=4 ("XY"): "XYXYXYXY" via overlap!)
    // - SourceCopy(4, delta=+8 -> src[8..12]="89AB")
    // Total target = b"0123XYXYXYXYXY89AB" (18 bytes)
    let expected = b"0123XYXYXYXYXY89AB".to_vec();
    let meta = b"<patch><name>BPS Test</name></patch>";

    let mut bps = Vec::from(*b"BPS1");
    encode_bps_vlq(base.len() as u64, &mut bps);
    encode_bps_vlq(expected.len() as u64, &mut bps);
    encode_bps_vlq(meta.len() as u64, &mut bps);
    bps.extend_from_slice(meta);

    // 1. SourceRead len 4: cmd = ((4-1)<<2)|0 = 12
    encode_bps_vlq(3 << 2, &mut bps);
    // 2. TargetRead len 2: cmd = ((2-1)<<2)|1 = 5
    encode_bps_vlq((1 << 2) | 1, &mut bps);
    bps.extend_from_slice(b"XY");
    // 3. TargetCopy len 8 from tgt_rel=4 (currently tgt_rel=0 -> +4 => encoded (4<<1)|0 = 8)
    encode_bps_vlq((7 << 2) | 3, &mut bps);
    encode_bps_vlq(8, &mut bps);
    // 4. SourceCopy len 4 from src_rel=8 (currently src_rel=0 -> +8 => encoded (8<<1)|0 = 16)
    encode_bps_vlq((3 << 2) | 2, &mut bps);
    encode_bps_vlq(16, &mut bps);

    bps.extend_from_slice(&crc32(&base).to_le_bytes());
    bps.extend_from_slice(&crc32(&expected).to_le_bytes());
    let pcrc = crc32(&bps);
    bps.extend_from_slice(&pcrc.to_le_bytes());

    let prev = preview_patch(&base, "game.sfc", &bps, "test.bps");
    assert_eq!(prev.format, PatchFormat::Bps);
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(expected.len() as u64));
    assert_eq!(apply_bps(&base, &bps).unwrap(), expected);

    // Negative: wrong base & corrupted patch CRC
    assert!(apply_bps(b"WRONG_BASE_BYTES", &bps).is_err());
    let mut bad = bps.clone();
    bad[bps.len() - 1] ^= 1;
    assert!(apply_bps(&base, &bad).is_err());
}

#[test]
fn ups_grow_shrink_and_already_patched_detection() {
    // 1. Grow: 10B -> 14B
    let base = b"HELLO_BASE".to_vec();
    let target = b"HeLLO_BASE_123".to_vec();
    let mut ups = Vec::from(*b"UPS1");
    encode_bps_vlq(base.len() as u64, &mut ups);
    encode_bps_vlq(target.len() as u64, &mut ups);
    // diff at 1 ('E'^'e'=0x20), then diff at 10..14 ("_123")
    encode_bps_vlq(1, &mut ups);
    ups.push(b'E' ^ b'e');
    ups.push(0x00); // offset now 3
    encode_bps_vlq(7, &mut ups); // offset now 10 ("_123" at 10..14)
    ups.extend_from_slice(b"_123");
    ups.push(0x00);
    ups.extend_from_slice(&crc32(&base).to_le_bytes());
    ups.extend_from_slice(&crc32(&target).to_le_bytes());
    let pcrc = crc32(&ups);
    ups.extend_from_slice(&pcrc.to_le_bytes());

    assert_eq!(apply_ups(&base, &ups).unwrap(), target);
    // Feeding target instead of base gives clear already-patched error
    let err = apply_ups(&target, &ups).unwrap_err();
    assert!(err.0.contains("already-patched"));

    // 2. Shrink: 14B -> 10B using reversible trailing XOR bytes past target.len()
    let mut shrink_ups = Vec::from(*b"UPS1");
    encode_bps_vlq(target.len() as u64, &mut shrink_ups);
    encode_bps_vlq(base.len() as u64, &mut shrink_ups);
    encode_bps_vlq(1, &mut shrink_ups);
    shrink_ups.push(b'e' ^ b'E');
    shrink_ups.push(0x00);
    encode_bps_vlq(7, &mut shrink_ups);
    shrink_ups.extend_from_slice(b"_123");
    shrink_ups.push(0x00);
    shrink_ups.extend_from_slice(&crc32(&target).to_le_bytes());
    shrink_ups.extend_from_slice(&crc32(&base).to_le_bytes());
    let spcrc = crc32(&shrink_ups);
    shrink_ups.extend_from_slice(&spcrc.to_le_bytes());
    assert_eq!(apply_ups(&target, &shrink_ups).unwrap(), base);
}

#[test]
fn ppf_v1_v2_v3_blockcheck_diz_tails_undo_and_tricky_offset() {
    // 1. PPF 1.0
    let base1 = b"AAAA0000".to_vec();
    let mut ppf1 = Vec::from(*b"PPF10");
    ppf1.push(0x00);
    ppf1.extend_from_slice(&[b' '; 50]);
    ppf1.extend_from_slice(&4u32.to_le_bytes());
    ppf1.push(4);
    ppf1.extend_from_slice(b"PPF1");
    assert_eq!(detect_patch_format(&ppf1), PatchFormat::Ppf);
    assert_eq!(&apply_ppf(&base1, &ppf1).unwrap(), b"AAAAPPF1");

    // 2. PPF 2.0 with 0x9320 blockcheck + 4-byte FILE_ID.DIZ tail
    let mut disc = vec![0x11u8; 0x9800];
    for i in 0..1024 {
        disc[0x9320 + i] = (i & 0xFF) as u8;
    }
    let mut ppf2 = Vec::from(*b"PPF20");
    ppf2.push(0x01);
    ppf2.extend_from_slice(&[b' '; 50]);
    ppf2.extend_from_slice(&(disc.len() as u32).to_le_bytes());
    ppf2.extend_from_slice(&disc[0x9320..0x9720]);
    ppf2.extend_from_slice(&0x100u32.to_le_bytes());
    ppf2.push(3);
    ppf2.extend_from_slice(b"V2!");
    let diz = b"PS1 Fix";
    ppf2.extend_from_slice(b"@BEGIN_FILE_ID.DIZ");
    ppf2.extend_from_slice(diz);
    ppf2.extend_from_slice(b"@END_FILE_ID.DIZ");
    ppf2.extend_from_slice(&(diz.len() as u32).to_le_bytes());

    let out2 = apply_ppf(&disc, &ppf2).unwrap();
    assert_eq!(&out2[0x100..0x103], b"V2!");
    let mut bad_disc = disc.clone();
    bad_disc[0x9325] ^= 0xFF;
    assert!(apply_ppf(&bad_disc, &ppf2).is_err());

    // 3. PPF 3.0 GI image (0x80A0), undo enabled, 2B DIZ tail, AND record offset 0x47454240 ("@BEG")!
    let mut gi_disc = vec![0x22u8; 0x9000];
    gi_disc[0x80A0..0x84A0].copy_from_slice(&vec![0x5Au8; 1024]);
    gi_disc[0x40..0x44].copy_from_slice(b"OLD!");

    let mut ppf3 = Vec::from(*b"PPF30");
    ppf3.push(0x02);
    ppf3.extend_from_slice(&[b' '; 50]);
    ppf3.push(1); // image_type = GI (0x80A0)
    ppf3.push(1); // blockcheck = ON
    ppf3.push(1); // undo = ON
    ppf3.push(0); // dummy
    ppf3.extend_from_slice(&gi_disc[0x80A0..0x84A0]);
    ppf3.extend_from_slice(&0x40u64.to_le_bytes());
    ppf3.push(4);
    ppf3.extend_from_slice(b"NEW!");
    ppf3.extend_from_slice(b"OLD!");
    let diz3 = b"MakePPF3 Official DIZ";
    ppf3.extend_from_slice(b"@BEGIN_FILE_ID.DIZ");
    ppf3.extend_from_slice(diz3);
    ppf3.extend_from_slice(b"@END_FILE_ID.DIZ");
    ppf3.extend_from_slice(&(diz3.len() as u16).to_le_bytes());

    let applied3 = apply_ppf(&gi_disc, &ppf3).unwrap();
    assert_eq!(&applied3[0x40..0x44], b"NEW!");
    let reverted3 = apply_ppf_undo(&applied3, &ppf3).unwrap();
    assert_eq!(reverted3, gi_disc);

    // 4. Verify record offset == 0x47454240 ("@BEG") is never misread as FILE_ID.DIZ
    let mut ppf3_big_off = Vec::from(*b"PPF30");
    ppf3_big_off.push(0x02);
    ppf3_big_off.extend_from_slice(&[b' '; 50]);
    ppf3_big_off.extend_from_slice(&[0, 0, 0, 0]);
    ppf3_big_off.extend_from_slice(&0x0040_4745_4240u64.to_le_bytes());
    assert!(preview_ppf(&[], &ppf3_big_off).is_err()); // truncated record, NOT silent stop at "@BEG"
}

#[test]
fn aps_n64_aps_gba_and_rup_ninja2_vectors() {
    // Ground-truth hash vectors matching RomPatcher.js TEST_DATA
    assert_eq!(
        crc16_ccitt_false(b"123456789"),
        0x29B1,
        "CRC-16/CCITT-FALSE known test vector"
    );
    let md5_hex: String = md5_digest(b"The quick brown fox jumps over the lazy dog")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(md5_hex, "9e107d9d372bb6826bd81d3542a419d6");

    // 1. APS N64 (.z64 header validation + literal + RLE)
    let mut n64_base = vec![0u8; 0x80];
    n64_base[0..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
    n64_base[0x10..0x18].copy_from_slice(b"CRC1CRC2");
    n64_base[0x3C..0x3F].copy_from_slice(b"SME");

    let mut aps_n64 = Vec::from(*b"APS10");
    aps_n64.push(1); // N64 header
    aps_n64.push(0);
    aps_n64.extend_from_slice(&[b' '; 50]);
    aps_n64.push(1); // .z64 big-endian
    aps_n64.extend_from_slice(b"SME");
    aps_n64.extend_from_slice(b"CRC1CRC2");
    aps_n64.extend_from_slice(&[0; 5]);
    aps_n64.extend_from_slice(&0x90u32.to_le_bytes()); // output size
    // Literal at 0x20
    aps_n64.extend_from_slice(&0x20u32.to_le_bytes());
    aps_n64.push(5);
    aps_n64.extend_from_slice(b"MARIO");
    // RLE (val, count) at 0x80
    aps_n64.extend_from_slice(&0x80u32.to_le_bytes());
    aps_n64.push(0);
    aps_n64.push(0x77);
    aps_n64.push(4);

    assert_eq!(detect_patch_format(&aps_n64), PatchFormat::ApsN64);
    let out_n64 = apply_aps_n64(&n64_base, &aps_n64).unwrap();
    assert_eq!(out_n64.len(), 0x90);
    assert_eq!(&out_n64[0x20..0x25], b"MARIO");
    assert_eq!(&out_n64[0x80..0x84], &[0x77; 4]);

    // 2. APS GBA (64 KiB block XOR + CRC-16)
    let gba_base = vec![0x10u8; 65536];
    let mut gba_target = gba_base.clone();
    gba_target[100..104].copy_from_slice(b"GBA!");
    let mut xor_blk = vec![0u8; 65536];
    for i in 0..65536 {
        xor_blk[i] = gba_base[i] ^ gba_target[i];
    }
    let mut aps_gba = Vec::from(*b"APS1");
    aps_gba.extend_from_slice(&(gba_base.len() as u32).to_le_bytes());
    aps_gba.extend_from_slice(&(gba_target.len() as u32).to_le_bytes());
    aps_gba.extend_from_slice(&0u32.to_le_bytes());
    aps_gba.extend_from_slice(&crc16_ccitt_false(&gba_base).to_le_bytes());
    aps_gba.extend_from_slice(&crc16_ccitt_false(&gba_target).to_le_bytes());
    aps_gba.extend_from_slice(&xor_blk);

    assert_eq!(detect_patch_format(&aps_gba), PatchFormat::ApsGba);
    assert_eq!(apply_aps_gba(&gba_base, &aps_gba).unwrap(), gba_target);

    // 3. RUP (NINJA2): grow + XOR + inverted overflow + forward & revert!
    let rup_base = b"0123456789ABCDEF".to_vec();
    let rup_target = b"0123XX6789ABCDEF_MORE".to_vec();
    let mut rup = Vec::from(*b"NINJA2");
    rup.resize(2048, 0);
    rup.push(0x01); // OPEN_NEW_FILE
    encode_rup_vlv(4, &mut rup);
    rup.extend_from_slice(b"game");
    rup.push(3); // SNES
    encode_rup_vlv(rup_base.len() as u64, &mut rup);
    encode_rup_vlv(rup_target.len() as u64, &mut rup);
    rup.extend_from_slice(&md5_digest(&rup_base));
    rup.extend_from_slice(&md5_digest(&rup_target));
    rup.push(b'A'); // ADD overflow
    let ov = b"_MORE";
    encode_rup_vlv(ov.len() as u64, &mut rup);
    rup.extend(ov.iter().map(|&b| b ^ 0xFF));
    rup.push(0x02); // XOR_RECORD
    encode_rup_vlv(4, &mut rup);
    encode_rup_vlv(2, &mut rup);
    rup.push(b'4' ^ b'X');
    rup.push(b'5' ^ b'X');
    rup.push(0x00); // END

    assert_eq!(detect_patch_format(&rup), PatchFormat::Rup);
    assert_eq!(apply_rup(&rup_base, &rup).unwrap(), rup_target);
}

#[test]
fn vcdiff_open_vcdiff_snark_vector_and_adler32() {
    // Official google/open-vcdiff `VCDiffStandardDecoderTest` vector
    let src = concat!(
        "\"Just the place for a Snark!\" the Bellman cried,\n",
        "As he landed his crew with care;\n",
        "Supporting each man on the top of the tide\n",
        "By a finger entwined in his hair.\n",
    )
    .as_bytes();
    let expected = concat!(
        "\"Just the place for a Snark! I have said it twice:\n",
        "That alone should encourage the crew.\n",
        "Just the place for a Snark! I have said it thrice:\n",
        "What I tell you three times is true.\"\n",
    )
    .as_bytes();

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x00]; // header
    patch.extend_from_slice(&[
        0x01, 0x81, 0x05, 0x00, 0x79, 0x81, 0x32, 0x00, 0x64, 0x0C, 0x03,
    ]);
    patch.extend_from_slice(
        b" I have said it twice:\nThat alone should encourage the crew.\nhrWhat I tel you three times is true.\"\n",
    );
    patch.extend_from_slice(&[
        0x13, 0x1C, 0x01, 0x3D, 0x23, 0x2C, 0xCB, 0x0A, 0x00, 0x02, 0x01, 0x1B,
    ]);
    patch.extend_from_slice(&[0x00, 0x58, 0x2D]);

    let prev = preview_patch(src, "snark.txt", &patch, "snark.xdelta");
    assert_eq!(prev.format, PatchFormat::Xdelta);
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(expected.len() as u64));
    assert_eq!(apply_xdelta(src, &patch).unwrap(), expected);

    // Same vector with xdelta3 VCD_ADLER32 (0x04) flag enabled and 4-byte BE Adler-32 after addr_len
    let mut adler_patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x00];
    adler_patch.extend_from_slice(&[
        0x05, 0x81, 0x05, 0x00, 0x7D, 0x81, 0x32, 0x00, 0x64, 0x0C, 0x03,
    ]);
    adler_patch.extend_from_slice(&adler32(expected).to_be_bytes());
    adler_patch.extend_from_slice(&patch[16..]);
    assert_eq!(apply_xdelta(src, &adler_patch).unwrap(), expected);

    // Tampered Adler-32 must fail cleanly
    let mut bad_adler = adler_patch.clone();
    bad_adler[16] ^= 1;
    assert!(apply_xdelta(src, &bad_adler).is_err());
}

#[test]
#[allow(clippy::vec_init_then_push)]
fn vcdiff_rfc3284_overlap_copy_target_window_appheader_and_custom_codetable() {
    // 1. Multi-window + VCD_APPHEADER + VCD_TARGET + overlapping target COPY + RUN
    let src = b"abcdefghijklmnop".to_vec();
    let w1_expected = b"abcdwxyzefghefghefghefghzzzz".to_vec(); // 28B
    let w2_expected = b"ABCDZZZZ".to_vec(); // copies "zzzz" from target? Actually uses VCD_TARGET for "wxyz" -> total 36B
    let _ = &w2_expected;

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x04]; // VCD_APPHEADER
    encode_vcd_varint(9, &mut patch);
    patch.extend_from_slice(b"test.rom/");

    // Window 1: VCD_SOURCE (0x01) + VCD_ADLER32 (0x04) = 0x05
    let data1 = b"wxyzefghz".to_vec();
    // Inst: COPY 4 (mode 0) [19=COPY0? 20=COPY size 4 mode 0!], ADD 4 [5], ADD 4 [5], COPY 12 (mode 0) [19 + varint 12], RUN 4 [0 + varint 4]
    let mut inst1 = Vec::new();
    inst1.push(20); // COPY 4 mode 0
    inst1.push(5); // ADD 4
    inst1.push(5); // ADD 4
    inst1.push(19);
    encode_vcd_varint(12, &mut inst1); // COPY size=12 mode 0
    inst1.push(0);
    encode_vcd_varint(4, &mut inst1); // RUN size=4
    let mut addr1 = Vec::new();
    encode_vcd_varint(0, &mut addr1); // addr=0 ("abcd" from src)
    encode_vcd_varint(24, &mut addr1); // here = 16 + 12 = 28; addr=24 = target_out[8] ("efgh") -> overlaps 12 bytes -> "efghefghefgh"!

    let mut win_body = Vec::new();
    encode_vcd_varint(w1_expected.len() as u64, &mut win_body);
    win_body.push(0x00);
    encode_vcd_varint(data1.len() as u64, &mut win_body);
    encode_vcd_varint(inst1.len() as u64, &mut win_body);
    encode_vcd_varint(addr1.len() as u64, &mut win_body);
    win_body.extend_from_slice(&adler32(&w1_expected).to_be_bytes());
    win_body.extend_from_slice(&data1);
    win_body.extend_from_slice(&inst1);
    win_body.extend_from_slice(&addr1);

    patch.push(0x05);
    encode_vcd_varint(16, &mut patch);
    encode_vcd_varint(0, &mut patch);
    encode_vcd_varint(win_body.len() as u64, &mut patch);
    patch.extend_from_slice(&win_body);

    // Window 2: VCD_TARGET (0x02) referencing decoded window 1 bytes 4..8 ("wxyz")
    let w2_out = b"OK:wxyz".to_vec();
    let data2 = b"OK:".to_vec();
    let inst2 = vec![4u8, 20u8]; // ADD 3, COPY 4 mode 0
    let addr2 = vec![0u8]; // addr=0 in target segment
    let mut wb2 = Vec::new();
    encode_vcd_varint(w2_out.len() as u64, &mut wb2);
    wb2.push(0x00);
    encode_vcd_varint(data2.len() as u64, &mut wb2);
    encode_vcd_varint(inst2.len() as u64, &mut wb2);
    encode_vcd_varint(addr2.len() as u64, &mut wb2);
    wb2.extend_from_slice(&data2);
    wb2.extend_from_slice(&inst2);
    wb2.extend_from_slice(&addr2);

    patch.push(0x02); // VCD_TARGET
    encode_vcd_varint(4, &mut patch);
    encode_vcd_varint(4, &mut patch);
    encode_vcd_varint(wb2.len() as u64, &mut patch);
    patch.extend_from_slice(&wb2);

    let mut full_expected = w1_expected.clone();
    full_expected.extend_from_slice(&w2_out);
    assert_eq!(apply_xdelta(&src, &patch).unwrap(), full_expected);

    // 2. Custom code table (VCD_CODETABLE = 0x02): customize opcode 255 to ADD 5
    // Encoded as VCD_SOURCE-style delta of default 1536B table: COPY 1536 (with opcode 255 changed at offsets 255 and 767)
    // Simpler: emit ADD 1536 literal customized table in delta encoding
    let mut custom_tbl_raw = vec![0u8; 1536];
    // Copy defaults manually from RFC 3284 layout for opcode 1 = ADD size 0 -> actually make opcode 1 = RUN 0, opcode 2 = ADD 6!
    custom_tbl_raw[1] = 2; // op1[1] = RUN, size=0
    custom_tbl_raw[2] = 1; // op1[2] = ADD, size=6
    custom_tbl_raw[512 + 2] = 6;
    let mut tbl_delta = Vec::new();
    let mut tbl_body = Vec::new();
    encode_vcd_varint(1536, &mut tbl_body);
    tbl_body.push(0);
    encode_vcd_varint(1536, &mut tbl_body);
    encode_vcd_varint(1 + 2, &mut tbl_body);
    encode_vcd_varint(0, &mut tbl_body);
    tbl_body.extend_from_slice(&custom_tbl_raw);
    tbl_body.push(1); // ADD size=0 (default code table)
    encode_vcd_varint(1536, &mut tbl_body);
    encode_vcd_varint(tbl_body.len() as u64, &mut tbl_delta);
    tbl_delta.extend_from_slice(&tbl_body);

    let mut ct_patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x02]; // VCD_CODETABLE
    encode_vcd_varint((2 + tbl_delta.len()) as u64, &mut ct_patch);
    ct_patch.push(4); // s_near
    ct_patch.push(3); // s_same
    ct_patch.extend_from_slice(&tbl_delta);
    // Window using custom opcode 2 (ADD 6) + opcode 1 (RUN 3)
    let ct_data = b"CUSTOM!";
    let mut ct_inst = vec![2u8, 1u8];
    encode_vcd_varint(3, &mut ct_inst);
    let mut ct_wb = Vec::new();
    encode_vcd_varint(9, &mut ct_wb);
    ct_wb.push(0);
    encode_vcd_varint(ct_data.len() as u64, &mut ct_wb);
    encode_vcd_varint(ct_inst.len() as u64, &mut ct_wb);
    encode_vcd_varint(0, &mut ct_wb);
    ct_wb.extend_from_slice(ct_data);
    ct_wb.extend_from_slice(&ct_inst);
    ct_patch.push(0x00);
    encode_vcd_varint(ct_wb.len() as u64, &mut ct_patch);
    ct_patch.extend_from_slice(&ct_wb);
    assert_eq!(&apply_xdelta(&[], &ct_patch).unwrap(), b"CUSTOM!!!");
}

#[test]
fn vcdiff_lzma2_multiwindow_real_liblzma_stream() {
    // Authentic liblzma (`lzma_easy_encoder(6, LZMA_CHECK_NONE)` + `LZMA_SYNC_FLUSH`) across 2 windows!
    const W1_PLAIN: &[u8] = &[
        82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67,
        72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82,
        79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72,
        95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79,
        77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95,
        68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77,
        95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68,
        65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 48, 49, 50, 51,
        52, 53, 54, 55, 56, 57, 65, 66, 67, 68, 69, 70, 170, 187, 204, 170, 187, 204, 170, 187,
        204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187,
        204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187, 204, 170, 187,
        204, 170, 187, 204,
    ];
    const W1_COMP: &[u8] = &[
        253, 55, 122, 88, 90, 0, 0, 0, 255, 18, 217, 65, 2, 0, 33, 1, 22, 0, 0, 0, 116, 47, 229,
        163, 224, 0, 243, 0, 46, 93, 0, 41, 19, 197, 211, 192, 46, 102, 56, 112, 27, 132, 140, 252,
        139, 150, 19, 34, 49, 192, 61, 73, 98, 40, 8, 112, 45, 160, 38, 242, 101, 22, 86, 220, 30,
        234, 241, 114, 56, 176, 240, 41, 103, 64, 157, 0, 0,
    ];
    const W2_PLAIN: &[u8] = &[
        82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67,
        72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82,
        79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72,
        95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79,
        77, 95, 80, 65, 84, 67, 72, 95, 68, 65, 84, 65, 95, 82, 79, 77, 95, 80, 65, 84, 67, 72, 95,
        68, 65, 84, 65, 95, 83, 69, 67, 79, 78, 68, 95, 87, 73, 78, 68, 79, 87, 95, 85, 80, 68, 65,
        84, 69, 68, 95, 66, 89, 84, 69, 83, 33, 17, 34, 51, 68, 17, 34, 51, 68, 17, 34, 51, 68, 17,
        34, 51, 68, 17, 34, 51, 68, 17, 34, 51, 68, 17, 34, 51, 68, 17, 34, 51, 68, 17, 34, 51, 68,
        17, 34, 51, 68,
    ];
    const W2_COMP: &[u8] = &[
        128, 0, 187, 0, 68, 0, 179, 15, 155, 68, 81, 229, 248, 53, 118, 159, 149, 8, 162, 160, 51,
        160, 136, 67, 176, 196, 22, 150, 205, 189, 229, 169, 9, 221, 18, 41, 171, 105, 110, 128,
        128, 248, 99, 102, 220, 25, 140, 129, 177, 170, 143, 184, 235, 100, 103, 84, 214, 221, 44,
        10, 167, 16, 245, 111, 236, 30, 224, 189, 137, 246, 77, 66, 54, 152,
    ];

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x01, 0x02]; // VCD_DECOMPRESS, VCD_LZMA_ID=2

    for (plain, comp) in [(W1_PLAIN, W1_COMP), (W2_PLAIN, W2_COMP)] {
        let mut data_sec = Vec::new();
        encode_vcd_varint(plain.len() as u64, &mut data_sec);
        data_sec.extend_from_slice(comp);

        let mut inst_sec = vec![1u8]; // ADD size=0 (varint)
        encode_vcd_varint(plain.len() as u64, &mut inst_sec);

        let mut wb = Vec::new();
        encode_vcd_varint(plain.len() as u64, &mut wb);
        wb.push(0x01); // VCD_DATACOMP
        encode_vcd_varint(data_sec.len() as u64, &mut wb);
        encode_vcd_varint(inst_sec.len() as u64, &mut wb);
        encode_vcd_varint(0, &mut wb);
        wb.extend_from_slice(&adler32(plain).to_be_bytes());
        wb.extend_from_slice(&data_sec);
        wb.extend_from_slice(&inst_sec);

        patch.push(0x04); // VCD_ADLER32
        encode_vcd_varint(wb.len() as u64, &mut patch);
        patch.extend_from_slice(&wb);
    }

    let mut expected = Vec::new();
    expected.extend_from_slice(W1_PLAIN);
    expected.extend_from_slice(W2_PLAIN);

    let prev = preview_patch(&[], "dummy.nds", &patch, "lzma_multi.xdelta");
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(expected.len() as u64));
    assert_eq!(apply_xdelta(&[], &patch).unwrap(), expected);
}

struct TestBitWriter {
    out: Vec<u8>,
    cur: u8,
    bit_pos: u8,
}

impl TestBitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            cur: 0,
            bit_pos: 0,
        }
    }

    fn write_bit(&mut self, b: u32) {
        if (b & 1) != 0 {
            self.cur |= 1 << self.bit_pos;
        }
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.out.push(self.cur);
            self.cur = 0;
            self.bit_pos = 0;
        }
    }

    fn write_bits_msb(&mut self, val: u32, n: usize) {
        for i in (0..n).rev() {
            self.write_bit((val >> i) & 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_pos > 0 {
            self.out.push(self.cur);
        }
        self.out
    }
}

#[test]
fn vcdiff_djw_groups1_and_groups2_skip_offset_decode() {
    // 1. Construct a valid DJW section (`groups = 1`, 2 distinct symbols 'A'=65, 'B'=66 with clen=1)
    // cl_clen: all codes present cleanly: code 1 (sym=0 RUN_0), code 2 (sym=1.. for MTF)
    // Use symbols 'A'(65) and 'B'(66) with clen=1 -> cl_mtf[13] == 1! Wait:
    // cl_mtf = [0, 4, 5, 6, 7, 8, 9, 10, 3, 11, 2, 12, 13, 1, ...]
    // We need symbols in cl_clen:
    //   sym 0 (RUN_0): len 1 (codeword 0)
    //   sym 14 (mtf = 13 -> value 1!): len 1 (codeword 1)
    // num_codes = 15 (encoded 15 - 7 = 8 in 4 bits).
    // Note canonical code for cl_clen[0]=1 -> 0; cl_clen[14]=1 -> 1.
    // Flat clen[0..256]:
    //   0..65 (65 zeros): emit RUN_0 rep 64 (s=0 -> sym0 -> 1, s=1..5: sym0 -> 2,4,8,16,32; sum = 63! Wait:
    //   1 + 2 + 4 + 8 + 16 + 32 = 63 zeros (6 syms of 0)! Wait + RUN_1(2^0=2)? 63 + 2 = 65! Or easier: use symbol idx 1..):
    // Even cleaner: place symbols at index 0 and 1!
    // Index 0 = clen 1 (sym 14 -> codeword 1 -> mtfvals[0] becomes 1, mtfvals[1] is 0!)
    // Index 1 = clen 1 (sym 0 -> RUN_0 -> rep=1 -> writes mtfvals[0] which is STILL 1!)
    // Index 2..256 (254 zeros): mtf = 1 -> writes mtfvals[1]=0 (swaps 0 to front!), then RUN_0 repeated!
    let mut bw = TestBitWriter::new();
    bw.write_bits_msb(0, 3); // groups = 1
    // num_codes = 15 (15 - 7 = 8)
    bw.write_bits_msb(8, 4);
    for i in 0..15 {
        let len = match i {
            0 => 2,  // sym 0 (RUN_0): 00
            1 => 2,  // sym 1 (RUN_1): 01
            2 => 2,  // sym 2 (MTF 1): 10
            14 => 2, // sym 14 (MTF 13 -> clen=1): 11
            _ => 0,
        };
        bw.write_bits_msb(len, 4);
    }
    // clen[0] = 1 -> emit sym 14 (11)
    bw.write_bits_msb(0b11, 2);
    // clen[1] = 1 -> emit sym 0 (00 -> rep 1 of mtf[0]=1)
    bw.write_bits_msb(0b00, 2);
    // clen[2] = 0 -> emit sym 2 (10 -> mtf=1 -> picks 0, moves 0 to front!)
    bw.write_bits_msb(0b10, 2);
    // Remaining 253 zeros: 1+2+4+8+16+32+64 = 127; + 128 = 255 > 253 -> encode 253 cleanly!
    // 253 in base (1,2) runs using sym0 (bit +0) and sym1 (bit +1) at bit shifts 2^0..2^6:
    // 253 = 1 + 2 + 4 + 8 + 16 + 32 + 64 + 126... wait each step adds (1 or 2) << s:
    // Sum_{s=0..6} c_s * 2^s where c_s in {1, 2}: subtract sum_{s=0..6} 2^s = 127 -> need extra 253 - 127 = 126!
    // 126 in 7-bit binary = 0b1111110 -> c_0 = 1 (sym0), c_1..c_6 = 2 (sym1)! Check: 1 + 4 + 8 + 16 + 32 + 64 + 128 = 253 EXACT!
    bw.write_bits_msb(0b00, 2); // s=0 -> 1
    for _ in 1..=6 {
        bw.write_bits_msb(0b01, 2); // sym1 -> 2 << s
    }
    // Payload: 5 bytes of [0, 1, 1, 0, 1] using table (sym 0 -> bit 0, sym 1 -> bit 1)
    let payload = [0u8, 1, 1, 0, 1];
    for &b in &payload {
        bw.write_bit(u32::from(b));
    }
    let djw_sec = bw.finish();

    let mut data_sec = Vec::new();
    encode_vcd_varint(payload.len() as u64, &mut data_sec);
    data_sec.extend_from_slice(&djw_sec);

    let inst_sec = vec![6u8]; // ADD 5
    let mut wb = Vec::new();
    encode_vcd_varint(payload.len() as u64, &mut wb);
    wb.push(0x01); // VCD_DATACOMP
    encode_vcd_varint(data_sec.len() as u64, &mut wb);
    encode_vcd_varint(inst_sec.len() as u64, &mut wb);
    encode_vcd_varint(0, &mut wb);
    wb.extend_from_slice(&data_sec);
    wb.extend_from_slice(&inst_sec);

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x01, 0x01]; // VCD_DECOMPRESS + DJW=1
    patch.push(0x00);
    encode_vcd_varint(wb.len() as u64, &mut patch);
    patch.extend_from_slice(&wb);

    assert_eq!(apply_xdelta(&[], &patch).unwrap(), payload);
}

#[test]
fn negative_malformed_patch_safety_checks() {
    // Legacy xdelta1 (%XDZ) rejected with helpful message
    let p = preview_patch(&[0; 16], "a.bin", b"%XDZ000", "old.xdelta");
    assert!(!p.supported);
    assert!(p.warning.unwrap().contains("xdelta1"));

    // VCDIFF combining VCD_SOURCE | VCD_TARGET rejected
    let bad_win = [
        0xD6, 0xC3, 0xC4, 0x00, 0x00, 0x03, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    assert!(apply_xdelta(&[0; 16], &bad_win).is_err());

    // Unsupported secondary compressor id rejected
    let bad_sec = [0xD6, 0xC3, 0xC4, 0x00, 0x01, 99, 0x00, 0x00];
    assert!(apply_xdelta(&[], &bad_sec).is_err());

    // IPS without EOF rejected
    assert!(apply_ips(&[0; 16], b"PATCH\x00\x00\x00\x00\x01A").is_err());

    // Random garbage never panics
    let garbage = [0xFFu8; 64];
    assert_eq!(detect_patch_format(&garbage), PatchFormat::Unknown);
    assert!(apply_patch_bytes(&[0; 16], &garbage).is_err());
}

#[test]
fn vcdiff_lzma2_mixed_uncompressed_and_compressed_real_liblzma() {
    // Authentic liblzma (`lzma_easy_encoder(6, LZMA_CHECK_NONE)` + `LZMA_SYNC_FLUSH`) stream:
    // Window 1 triggers an uncompressed raw dict-reset chunk (`0x01`),
    // Window 2 switches to a property+state compressed chunk (`0xC0`) referencing Window 1's uncompressed dictionary!
    const W1_PLAIN: &[u8] = &[
        252, 132, 80, 122, 244, 227, 82, 9, 62, 77, 156, 11, 13, 76, 132, 253, 149, 239, 211, 185,
        157, 104, 48, 112, 201, 102, 77, 103, 165, 51, 211, 114, 113, 141, 14, 49, 175, 70, 88, 12,
        109, 154, 71, 239, 82, 84, 150, 197, 107, 159, 212, 182, 179, 173, 206, 33, 100, 9, 190,
        88, 0, 189, 48, 30, 30, 35, 184, 225, 245, 140, 85, 184, 170, 146, 163, 27, 89, 61, 196,
        100, 229, 216, 13, 9, 128, 145, 112, 150, 249, 211, 172, 109, 201, 100, 54, 62, 219, 61,
        229, 68, 31, 45, 97, 68, 205, 44, 74, 71, 121, 128, 39, 18, 220, 146, 21, 106, 92, 141, 44,
        9, 96, 188, 176, 94, 86, 160, 252, 8,
    ];
    const W1_COMP: &[u8] = &[
        253, 55, 122, 88, 90, 0, 0, 0, 255, 18, 217, 65, 2, 0, 33, 1, 22, 0, 0, 0, 116, 47, 229,
        163, 1, 0, 127, 252, 132, 80, 122, 244, 227, 82, 9, 62, 77, 156, 11, 13, 76, 132, 253, 149,
        239, 211, 185, 157, 104, 48, 112, 201, 102, 77, 103, 165, 51, 211, 114, 113, 141, 14, 49,
        175, 70, 88, 12, 109, 154, 71, 239, 82, 84, 150, 197, 107, 159, 212, 182, 179, 173, 206,
        33, 100, 9, 190, 88, 0, 189, 48, 30, 30, 35, 184, 225, 245, 140, 85, 184, 170, 146, 163,
        27, 89, 61, 196, 100, 229, 216, 13, 9, 128, 145, 112, 150, 249, 211, 172, 109, 201, 100,
        54, 62, 219, 61, 229, 68, 31, 45, 97, 68, 205, 44, 74, 71, 121, 128, 39, 18, 220, 146, 21,
        106, 92, 141, 44, 9, 96, 188, 176, 94, 86, 160, 252, 8,
    ];
    const W2_PLAIN: &[u8] = &[
        252, 132, 80, 122, 244, 227, 82, 9, 62, 77, 156, 11, 13, 76, 132, 253, 149, 239, 211, 185,
        157, 104, 48, 112, 201, 102, 77, 103, 165, 51, 211, 114, 84, 65, 85, 95, 79, 77, 69, 71,
        65, 95, 80, 65, 84, 67, 72, 95, 69, 78, 71, 73, 78, 69, 95, 86, 67, 68, 73, 70, 70, 95, 84,
        65, 85, 95, 79, 77, 69, 71, 65, 95, 80, 65, 84, 67, 72, 95, 69, 78, 71, 73, 78, 69, 95, 86,
        67, 68, 73, 70, 70, 95, 84, 65, 85, 95, 79, 77, 69, 71, 65, 95, 80, 65, 84, 67, 72, 95, 69,
        78, 71, 73, 78, 69, 95, 86, 67, 68, 73, 70, 70, 95,
    ];
    const W2_COMP: &[u8] = &[
        192, 0, 121, 0, 78, 93, 0, 176, 227, 122, 84, 32, 149, 227, 129, 192, 144, 166, 98, 215,
        138, 133, 190, 206, 25, 77, 30, 206, 179, 249, 127, 95, 229, 65, 177, 203, 3, 197, 155,
        238, 18, 104, 37, 199, 131, 157, 196, 59, 117, 12, 169, 143, 248, 108, 177, 43, 74, 251,
        18, 11, 114, 245, 30, 192, 4, 100, 116, 108, 193, 147, 82, 254, 160, 164, 246, 102, 249,
        196, 177, 207, 217, 184, 23, 90, 169,
    ];

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x01, 0x02];
    for (plain, comp) in [(W1_PLAIN, W1_COMP), (W2_PLAIN, W2_COMP)] {
        let mut data_sec = Vec::new();
        encode_vcd_varint(plain.len() as u64, &mut data_sec);
        data_sec.extend_from_slice(comp);
        let mut inst_sec = vec![1u8];
        encode_vcd_varint(plain.len() as u64, &mut inst_sec);
        let mut wb = Vec::new();
        encode_vcd_varint(plain.len() as u64, &mut wb);
        wb.push(0x01);
        encode_vcd_varint(data_sec.len() as u64, &mut wb);
        encode_vcd_varint(inst_sec.len() as u64, &mut wb);
        encode_vcd_varint(0, &mut wb);
        wb.extend_from_slice(&adler32(plain).to_be_bytes());
        wb.extend_from_slice(&data_sec);
        wb.extend_from_slice(&inst_sec);
        patch.push(0x04);
        encode_vcd_varint(wb.len() as u64, &mut patch);
        patch.extend_from_slice(&wb);
    }

    let mut expected = Vec::new();
    expected.extend_from_slice(W1_PLAIN);
    expected.extend_from_slice(W2_PLAIN);
    assert_eq!(apply_xdelta(&[], &patch).unwrap(), expected);
}

#[test]
fn vcdiff_address_cache_all_modes_and_paired_opcodes() {
    // Exercises ALL 9 AddressCache modes (0=SELF, 1=HERE, 2..5=NEAR[0..3], 6..8=SAME[0..2] 1-byte raw)
    // AND paired instructions in all 3 ranges: 163..=234, 235..=246, and 247..=255!
    // Paired code indices:
    // - 163: ADD(1) + COPY(4, mode 0=SELF)
    // - 235: ADD(1) + COPY(4, mode 6=SAME[0])
    // - 247: COPY(4, mode 0=SELF) + ADD(1)
    let src = b"AAAABBBBCCCCDDDDEEEEFFFF".to_vec(); // 24 bytes: A@0, B@4, C@8, D@12, E@16, F@20
    let mut inst = Vec::new();
    let mut addr = Vec::new();
    let mut data = Vec::new();

    // Seed cache with 4 addresses via mode 0 (`COPY size=4, mode=0` -> opcode 20):
    // Step 1: A@0 (near=[0,0,0,0], same[0]=0)
    inst.push(20);
    encode_vcd_varint(0, &mut addr);
    // Step 2: B@4 (near=[0,4,0,0], same[4]=4)
    inst.push(20);
    encode_vcd_varint(4, &mut addr);
    // Step 3: C@8 (near=[0,4,8,0], same[8]=8)
    inst.push(20);
    encode_vcd_varint(8, &mut addr);
    // Step 4: D@12 (near=[0,4,8,12], same[12]=12)
    inst.push(20);
    encode_vcd_varint(12, &mut addr);
    // Step 5: HERE mode 1 (`COPY size=4, mode=1` -> opcode 36): copy from addr=16 ("EEEE");
    // currently output len = 16 -> here = 24 + 16 = 40 -> delta = 40 - 16 = 24!
    inst.push(36);
    encode_vcd_varint(24, &mut addr); // addr=16 (next_slot now 0: near=[16,4,8,12], same[16]=16)
    // Step 6: NEAR[0] mode 2 (`COPY size=4, mode=2` -> opcode 52): near[0]+4=20 ("FFFF")!
    inst.push(52);
    encode_vcd_varint(4, &mut addr); // addr=20 (near=[16,20,8,12])
    // Step 7: NEAR[1] mode 3 (`COPY size=4, mode=3` -> opcode 68): near[1]+0=20 ("FFFF")!
    inst.push(68);
    encode_vcd_varint(0, &mut addr); // addr=20 (near=[16,20,20,12])
    // Step 8: NEAR[2] mode 4 (`COPY size=4, mode=4` -> opcode 84): near[2]+0=20 ("FFFF")!
    inst.push(84);
    encode_vcd_varint(0, &mut addr); // addr=20 (near=[16,20,20,20])
    // Step 9: NEAR[3] mode 5 (`COPY size=4, mode=5` -> opcode 100): near[3]+0=20 ("FFFF")!
    inst.push(100);
    encode_vcd_varint(0, &mut addr); // addr=20 (same[20]=20; near=[20,20,20,20])
    // Step 10: SAME[0] mode 6 (`COPY size=4, mode=6` -> opcode 116): 1-byte raw index `4` -> same[0*256 + 4] == 4 ("BBBB")!
    inst.push(116);
    addr.push(4);
    // Step 11: Paired 163 (`ADD(1) + COPY(4, mode 0=SELF)`): adds '!', copies A@0
    inst.push(163);
    data.push(b'!');
    encode_vcd_varint(0, &mut addr);
    // Step 12: Paired 235 (`ADD(1) + COPY(4, mode 6=SAME[0])`): adds '?', copies D@12 via raw 1-byte `12`!
    inst.push(235);
    data.push(b'?');
    addr.push(12);
    // Step 13: Paired 247 (`COPY(4, mode 0=SELF) + ADD(1)`): copies E@16, adds '#'
    inst.push(247);
    encode_vcd_varint(16, &mut addr);
    data.push(b'#');

    let expected = b"AAAABBBBCCCCDDDDEEEEFFFFFFFFFFFFFFFFBBBB!AAAA?DDDDEEEE#".to_vec();
    let mut wb = Vec::new();
    encode_vcd_varint(expected.len() as u64, &mut wb);
    wb.push(0x00);
    encode_vcd_varint(data.len() as u64, &mut wb);
    encode_vcd_varint(inst.len() as u64, &mut wb);
    encode_vcd_varint(addr.len() as u64, &mut wb);
    wb.extend_from_slice(&data);
    wb.extend_from_slice(&inst);
    wb.extend_from_slice(&addr);

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x00, 0x01]; // VCD_SOURCE
    encode_vcd_varint(src.len() as u64, &mut patch);
    encode_vcd_varint(0, &mut patch);
    encode_vcd_varint(wb.len() as u64, &mut patch);
    patch.extend_from_slice(&wb);
    assert_eq!(apply_xdelta(&src, &patch).unwrap(), expected);

    // Also verify SAME[1] (mode 7 -> opcode 132) and SAME[2] (mode 8 -> opcode 148) with addrs 260 & 516
    let mut big_src = vec![b'.'; 528];
    big_src[260..264].copy_from_slice(b"SM1!");
    big_src[516..520].copy_from_slice(b"SM2!");
    let s_inst = vec![20u8, 20u8, 132u8, 148u8]; // COPY(4, mode 0)x2 to seed cache, then SAME[1](260->byte 4), SAME[2](516->byte 4)
    let mut s_addr = Vec::new();
    encode_vcd_varint(260, &mut s_addr);
    encode_vcd_varint(516, &mut s_addr);
    s_addr.push(4); // (260 / 256) % 3 = 1 -> same[1*256 + 4] = 260
    s_addr.push(4); // (516 / 256) % 3 = 2 -> same[2*256 + 4] = 516
    let mut swb = Vec::new();
    encode_vcd_varint(16, &mut swb);
    swb.push(0);
    encode_vcd_varint(0, &mut swb);
    encode_vcd_varint(s_inst.len() as u64, &mut swb);
    encode_vcd_varint(s_addr.len() as u64, &mut swb);
    swb.extend_from_slice(&s_inst);
    swb.extend_from_slice(&s_addr);
    let mut spatch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x00, 0x01];
    encode_vcd_varint(big_src.len() as u64, &mut spatch);
    encode_vcd_varint(0, &mut spatch);
    encode_vcd_varint(swb.len() as u64, &mut spatch);
    spatch.extend_from_slice(&swb);
    assert_eq!(
        &apply_xdelta(&big_src, &spatch).unwrap(),
        b"SM1!SM2!SM1!SM2!"
    );
}

#[test]
fn vcdiff_djw_multi_group_sector_selectors_and_skip_offset() {
    // Tests `groups = 2`, `sector_size = 5`, `skip_offset = 256` zero-skip on Group 1,
    // and the Huffman-compressed sector selector table switching Group 0 <-> Group 1!
    // cl_clen codes (Kraft sum 2*(1/4) + 4*(1/8) = 1.0):
    //   sym 0  (RUN_0):          len 2 -> 00
    //   sym 1  (RUN_1):          len 2 -> 01
    //   sym 2  (mtf=1):          len 3 -> 100
    //   sym 3  (mtf=2):          len 3 -> 101
    //   sym 11 (mtf=10 -> val 2):len 3 -> 110
    //   sym 14 (mtf=13 -> val 1):len 3 -> 111
    let mut bw = TestBitWriter::new();
    bw.write_bits_msb(1, 3); // groups = 2
    bw.write_bits_msb(0, 5); // sector_size = (0 + 1) * 5 = 5
    bw.write_bits_msb(8, 4); // num_codes = 15 (15 - 7 = 8)
    for i in 0..15 {
        let len = match i {
            0 | 1 => 2,
            2 | 3 | 11 | 14 => 3,
            _ => 0,
        };
        bw.write_bits_msb(len, 4);
    }

    // Group 0 clen[0..256]: [2, 2, 2, 2, 0, ..., 0] (0..=3 -> 00, 01, 10, 11)
    bw.write_bits_msb(0b110, 3); // clen[0] = 2 (sym 11 -> mtf=[2,0,4,...])
    bw.write_bits_msb(0b00, 2); // s=0: 1 of 2 (clen[1]=2)
    bw.write_bits_msb(0b00, 2); // s=1: 2 of 2 (clen[2..=3]=2)
    bw.write_bits_msb(0b100, 3); // clen[4] = 0 (sym 2 -> mtf=1 -> mtf=[0,2,4,...], s=0)
    // Remaining 251 zeros = 1 + 2 + 8 + 16 + 32 + 64 + 128
    bw.write_bits_msb(0b00, 2);
    bw.write_bits_msb(0b00, 2);
    for _ in 0..5 {
        bw.write_bits_msb(0b01, 2);
    }

    // Group 1 clen[0..4]: [2, 2, 1, 0] (2->0, 0->10, 1->11); clen[4..256] skipped via skip_offset=256!
    bw.write_bits_msb(0b100, 3); // clen[0] = 2 (sym 2 -> mtf=[2,0,4,...,1@13], s=0)
    bw.write_bits_msb(0b00, 2); // clen[1] = 2 (sym 0 -> s=0 -> rep 1 of 2)
    bw.write_bits_msb(0b111, 3); // clen[2] = 1 (sym 14 -> mtf=[1,2,0,...], s=0)
    bw.write_bits_msb(0b101, 3); // clen[3] = 0 (sym 3 -> mtf=2 -> picks 0, mtf=[0,1,2,...], s=0)

    // Sector selector table (groups+1 = 3 entries: [1, 2, 2] -> 0:0, 1:10, 2:11)
    bw.write_bits_msb(1, 3);
    bw.write_bits_msb(2, 3);
    bw.write_bits_msb(2, 3);
    // Sector 0 = group 0 (sym 0 -> 0); Sector 1 = group 1 (sym 2 -> 11)
    bw.write_bits_msb(0b0, 1);
    bw.write_bits_msb(0b11, 2);

    // Payload (10 bytes = 2 sectors of 5):
    // Sector 0 (Group 0: 0->00, 1->01, 2->10, 3->11): [0, 1, 2, 3, 0]
    for sym in [0u32, 1, 2, 3, 0] {
        bw.write_bits_msb(sym, 2);
    }
    // Sector 1 (Group 1: 2->0, 0->10, 1->11): [2, 0, 1, 2, 1]
    bw.write_bits_msb(0b0, 1);
    bw.write_bits_msb(0b10, 2);
    bw.write_bits_msb(0b11, 2);
    bw.write_bits_msb(0b0, 1);
    bw.write_bits_msb(0b11, 2);

    let djw_sec = bw.finish();
    let expected = vec![0u8, 1, 2, 3, 0, 2, 0, 1, 2, 1];
    let mut data_sec = Vec::new();
    encode_vcd_varint(expected.len() as u64, &mut data_sec);
    data_sec.extend_from_slice(&djw_sec);

    let inst_sec = vec![11u8]; // ADD size=10
    let mut wb = Vec::new();
    encode_vcd_varint(expected.len() as u64, &mut wb);
    wb.push(0x01); // VCD_DATACOMP
    encode_vcd_varint(data_sec.len() as u64, &mut wb);
    encode_vcd_varint(inst_sec.len() as u64, &mut wb);
    encode_vcd_varint(0, &mut wb);
    wb.extend_from_slice(&data_sec);
    wb.extend_from_slice(&inst_sec);

    let mut patch = vec![0xD6, 0xC3, 0xC4, 0x00, 0x01, 0x01, 0x00];
    encode_vcd_varint(wb.len() as u64, &mut patch);
    patch.extend_from_slice(&wb);
    assert_eq!(apply_xdelta(&[], &patch).unwrap(), expected);
}

#[test]
fn vcdiff_fgk_adaptive_huffman_multiwindow() {
    // Authentic `xdelta3 -e -S fgk -W 16384` output across 2 windows (verifying persistent
    // `xdelta3-fgk.h` adaptive tree evolution & multi-window Adler-32 validation).
    let mut src = Vec::with_capacity(32300);
    for i in 0..1700usize {
        src.extend_from_slice(format!("ROW_{i:04}_DATA_XXXX\n").as_bytes());
    }
    let mut expected = src.clone();
    for k in 0..30usize {
        let off = k * 500;
        let msg = format!(
            "MOD_{k:03}_{}!\n",
            ((b'A' + (k % 26) as u8) as char).to_string().repeat(4)
        );
        expected[off..off + msg.len()].copy_from_slice(msg.as_bytes());
    }
    for k in 0..30usize {
        let off = 16400 + k * 450;
        let msg = format!(
            "MOD_{:03}_{}?\n",
            k + 100,
            ((b'a' + (k % 26) as u8) as char).to_string().repeat(4)
        );
        if off + msg.len() <= expected.len() {
            expected[off..off + msg.len()].copy_from_slice(msg.as_bytes());
        }
    }

    const PATCH: &[u8] = &[
        214, 195, 196, 0, 5, 16, 15, 102, 103, 107, 53, 95, 116, 47, 47, 102, 103, 107, 53, 95,
        115, 47, 5, 255, 117, 11, 130, 63, 129, 128, 0, 7, 129, 51, 91, 37, 12, 37, 35, 20, 129,
        86, 178, 228, 16, 137, 14, 24, 182, 135, 0, 86, 32, 12, 80, 132, 174, 130, 119, 69, 17, 9,
        93, 29, 158, 80, 169, 122, 208, 85, 221, 38, 190, 160, 219, 129, 171, 186, 28, 27, 186, 70,
        56, 147, 220, 244, 13, 186, 56, 56, 126, 13, 17, 22, 186, 220, 176, 11, 223, 206, 23, 208,
        13, 192, 118, 122, 85, 222, 15, 93, 87, 88, 55, 253, 145, 219, 28, 221, 96, 181, 205, 146,
        53, 165, 135, 181, 180, 162, 86, 61, 125, 13, 59, 177, 54, 53, 172, 150, 127, 36, 70, 141,
        123, 3, 38, 80, 142, 96, 61, 43, 124, 132, 232, 68, 88, 63, 62, 91, 226, 115, 31, 88, 175,
        222, 234, 224, 238, 14, 88, 79, 150, 183, 120, 183, 59, 172, 186, 155, 75, 188, 251, 186,
        193, 58, 185, 104, 70, 83, 23, 88, 7, 71, 249, 136, 239, 8, 171, 103, 38, 107, 141, 60, 74,
        7, 91, 101, 35, 105, 117, 211, 192, 134, 91, 201, 89, 149, 72, 21, 26, 129, 25, 240, 144,
        8, 140, 9, 72, 6, 50, 232, 243, 90, 228, 248, 154, 242, 0, 49, 29, 244, 159, 117, 36, 29,
        125, 71, 207, 209, 119, 11, 194, 29, 136, 241, 43, 253, 10, 191, 210, 175, 35, 111, 228,
        109, 249, 34, 95, 203, 23, 169, 86, 182, 188, 145, 183, 229, 21, 61, 115, 128, 226, 228,
        134, 76, 25, 52, 252, 26, 195, 229, 151, 76, 163, 178, 48, 130, 119, 228, 89, 26, 186, 109,
        217, 135, 197, 164, 240, 137, 35, 4, 126, 192, 130, 112, 190, 182, 109, 113, 178, 112, 178,
        109, 219, 182, 109, 219, 182, 109, 219, 182, 109, 219, 182, 93, 96, 181, 96, 34, 109, 23,
        233, 1, 177, 109, 219, 182, 52, 5, 129, 252, 33, 11, 130, 87, 252, 44, 7, 129, 70, 85, 49,
        108, 147, 180, 158, 129, 90, 4, 163, 76, 16, 70, 194, 93, 248, 11, 4, 48, 243, 143, 7, 215,
        199, 79, 187, 43, 251, 188, 112, 189, 52, 189, 223, 242, 155, 7, 46, 195, 203, 219, 187,
        30, 185, 225, 82, 60, 189, 212, 120, 185, 11, 174, 191, 189, 167, 7, 47, 59, 225, 194, 236,
        236, 61, 122, 215, 195, 117, 183, 117, 147, 96, 179, 23, 92, 63, 23, 87, 9, 94, 251, 193,
        53, 186, 248, 56, 177, 63, 125, 225, 26, 156, 221, 28, 185, 122, 195, 229, 59, 121, 58,
        226, 247, 132, 203, 51, 243, 112, 24, 236, 1, 87, 98, 234, 232, 178, 218, 29, 174, 200,
        196, 205, 101, 169, 27, 92, 129, 181, 189, 203, 124, 122, 184, 52, 43, 39, 151, 153, 76,
        112, 41, 150, 142, 138, 255, 25, 225, 226, 44, 28, 20, 191, 51, 192, 37, 168, 91, 203, 214,
        159, 244, 112, 145, 106, 182, 178, 175, 116, 112, 81, 170, 54, 138, 154, 180, 112, 161, 58,
        250, 154, 232, 248, 112, 17, 114, 86, 154, 136, 84, 112, 193, 50, 150, 154, 200, 148, 112,
        97, 82, 22, 26, 142, 225, 24, 129, 26, 4, 20, 21, 80, 135, 106, 177, 105, 187, 208, 118,
        158, 6, 239, 241, 17, 143, 196, 93, 82, 163, 66, 245, 88, 198, 163, 89, 175, 101, 105, 138,
        67, 94, 143, 188, 3, 121, 39, 250, 14, 236, 221, 196, 187, 200, 119, 147, 239, 98, 222,
        205, 236, 182, 139, 121, 133, 121, 23, 179, 10, 183, 126, 110, 89, 39, 227, 178, 175, 113,
        203, 82, 30, 183, 60, 205, 185, 229, 161, 38, 240, 23, 1, 7, 127, 157, 231, 6, 101, 6, 71,
        129, 87, 84, 210, 133, 210, 90, 139, 232, 225, 17, 37, 60, 34, 34, 170, 170, 170, 170, 170,
        170, 170, 170, 170, 170, 170, 170, 234, 238, 238, 110, 234, 19, 105, 3, 244, 134, 238, 238,
        238, 238, 2,
    ];

    let prev = preview_patch(&src, "fgk5_s", PATCH, "fgk5.xdelta");
    assert_eq!(prev.format, PatchFormat::Xdelta);
    assert!(prev.supported);
    assert_eq!(prev.expected_output_bytes, Some(expected.len() as u64));
    assert_eq!(apply_xdelta(&src, PATCH).unwrap(), expected);
}

#[test]
fn vcdiff_lzma2_real_xdelta3_trailing_normalize_regression() {
    // Authentic `xdelta3 -e -S lzma` JSON delta patch where sections end with a
    // final range-coder normalization byte (`0x00`) flushed after the last symbol.
    let mut src = Vec::new();
    for i in 0..40 {
        src.extend_from_slice(format!("{{\"id\":{i},\"name\":\"Game_{}\"}}\n", i % 7).as_bytes());
    }
    src.pop(); // xdelta3 input had "\n".join(...) without trailing newline
    let mut expected = Vec::new();
    for i in 0..45 {
        expected.extend_from_slice(
            format!("{{\"id\":{i},\"name\":\"Hack_{}\",\"v\":2}}\n", i % 9).as_bytes(),
        );
    }
    expected.pop();

    const PATCH: &[u8] = &[
        214, 195, 196, 0, 5, 2, 11, 108, 122, 95, 116, 47, 47, 108, 122, 95, 115, 47, 5, 135, 99,
        0, 130, 42, 139, 21, 7, 66, 111, 111, 118, 2, 129, 236, 50, 253, 55, 122, 88, 90, 0, 0, 0,
        255, 18, 217, 65, 2, 0, 33, 1, 12, 0, 0, 0, 143, 152, 65, 156, 224, 0, 49, 0, 34, 93, 0,
        36, 24, 72, 102, 219, 195, 151, 84, 65, 57, 95, 52, 55, 0, 121, 215, 139, 176, 5, 170, 25,
        13, 46, 31, 224, 188, 193, 67, 130, 209, 36, 200, 0, 0, 129, 11, 253, 55, 122, 88, 90, 0,
        0, 0, 255, 18, 217, 65, 2, 0, 33, 1, 12, 0, 0, 0, 143, 152, 65, 156, 224, 0, 138, 0, 78,
        93, 0, 16, 3, 128, 113, 71, 62, 8, 65, 213, 63, 172, 240, 56, 31, 44, 239, 175, 21, 244,
        243, 250, 177, 162, 93, 79, 98, 209, 58, 90, 177, 227, 239, 39, 102, 1, 170, 62, 61, 88,
        177, 174, 204, 225, 110, 133, 114, 244, 159, 0, 15, 159, 72, 237, 50, 82, 178, 5, 63, 60,
        16, 7, 17, 60, 127, 129, 240, 73, 67, 9, 162, 20, 124, 85, 248, 45, 255, 194, 192, 112,
        253, 55, 122, 88, 90, 0, 0, 0, 255, 18, 217, 65, 2, 0, 33, 1, 12, 0, 0, 0, 143, 152, 65,
        156, 224, 0, 111, 0, 79, 93, 0, 0, 6, 102, 234, 141, 222, 203, 254, 177, 168, 118, 108,
        215, 141, 9, 166, 218, 25, 27, 168, 37, 71, 65, 19, 242, 112, 139, 53, 166, 91, 204, 87,
        36, 86, 19, 190, 91, 122, 251, 242, 21, 19, 157, 3, 204, 64, 170, 253, 142, 35, 16, 91,
        109, 218, 208, 171, 16, 178, 34, 19, 108, 62, 241, 94, 30, 204, 39, 82, 67, 207, 110, 248,
        226, 165, 142, 219, 177, 64, 0,
    ];

    assert_eq!(apply_xdelta(&src, PATCH).unwrap(), expected);
}

#[test]
fn bps_negative_source_copy_and_64bit_vlq() {
    // Verify 64-bit >4 GiB VLQ round-trips in `bps_ups::read_vlq`
    for v in [0u64, 127, 128, 0xFFFF_FFFF, 0x1_0000_0005, 0x10_ABCD_EF01] {
        let mut buf = Vec::new();
        encode_bps_vlq(v, &mut buf);
        let mut c = 0usize;
        assert_eq!(bps_ups::read_vlq(&buf, &mut c).unwrap(), v);
        assert_eq!(c, buf.len());
    }

    // Verify negative relative offset in SourceCopy (jump backward in source ROM)
    let base = b"AAAABBBBCCCC".to_vec(); // 12B
    let expected = b"CCCCAAAA".to_vec(); // 8B: copy "CCCC"@8 (+8), then "AAAA"@0 (src_rel is 12 -> -12!)
    let mut bps = Vec::from(*b"BPS1");
    encode_bps_vlq(base.len() as u64, &mut bps);
    encode_bps_vlq(expected.len() as u64, &mut bps);
    encode_bps_vlq(0, &mut bps);
    // SourceCopy 4, delta = +8 -> ((8 << 1) | 0) = 16
    encode_bps_vlq((3 << 2) | 2, &mut bps);
    encode_bps_vlq(16, &mut bps);
    // After copying 4 bytes starting at 8, src_rel == 12. Target addr 0 => delta = -12 => ((12 << 1) | 1) = 25!
    encode_bps_vlq((3 << 2) | 2, &mut bps);
    encode_bps_vlq(25, &mut bps);
    bps.extend_from_slice(&crc32(&base).to_le_bytes());
    bps.extend_from_slice(&crc32(&expected).to_le_bytes());
    let pcrc = crc32(&bps);
    bps.extend_from_slice(&pcrc.to_le_bytes());
    assert_eq!(apply_bps(&base, &bps).unwrap(), expected);
}

#[test]
fn ppf_v2_size_mismatch_and_v3_bin_blockcheck_and_no_undo() {
    // 1. PPF 2.0 size mismatch must fail even without blockcheck mismatch
    let mut ppf2 = Vec::from(*b"PPF20");
    ppf2.push(0x01);
    ppf2.extend_from_slice(&[b' '; 50]);
    ppf2.extend_from_slice(&1024u32.to_le_bytes());
    ppf2.extend_from_slice(&[0u8; 1024]);
    ppf2.extend_from_slice(&0u32.to_le_bytes());
    ppf2.push(1);
    ppf2.push(0xAA);
    assert!(apply_ppf(&vec![0u8; 512], &ppf2).is_err());

    // 2. PPF 3.0 BIN image_type=0 (0x9320), blockcheck=1, undo=0
    let mut bin = vec![0x33u8; 0x9800];
    bin[0x9320..0x9720].fill(0x77);
    let mut ppf3_bin = Vec::from(*b"PPF30");
    ppf3_bin.push(0x02);
    ppf3_bin.extend_from_slice(&[b' '; 50]);
    ppf3_bin.push(0); // BIN = 0x9320
    ppf3_bin.push(1); // blockcheck = ON
    ppf3_bin.push(0); // undo = OFF
    ppf3_bin.push(0);
    ppf3_bin.extend_from_slice(&bin[0x9320..0x9720]);
    ppf3_bin.extend_from_slice(&0x10u64.to_le_bytes());
    ppf3_bin.push(2);
    ppf3_bin.extend_from_slice(b"OK");

    let out = apply_ppf(&bin, &ppf3_bin).unwrap();
    assert_eq!(&out[0x10..0x12], b"OK");
    // Corrupt blockcheck byte -> fails
    let mut bad_bin = bin.clone();
    bad_bin[0x9321] ^= 1;
    assert!(apply_ppf(&bad_bin, &ppf3_bin).is_err());
    // Undo on undo=0 PPF3 rejected cleanly
    assert!(apply_ppf_undo(&out, &ppf3_bin).is_err());
}

#[test]
fn aps_rup_error_and_revert_edge_cases() {
    // 1. APS N64 with RLE count=0 (no-op fill) + payload shrink/extend
    let n64_base = vec![0x11u8; 8];
    let mut aps = Vec::from(*b"APS10");
    aps.push(0);
    aps.push(0);
    aps.extend_from_slice(&[b' '; 50]);
    aps.extend_from_slice(&8u32.to_le_bytes());
    aps.extend_from_slice(&2u32.to_le_bytes());
    aps.push(0x00); // RLE marker
    aps.push(0x99); // fill byte
    aps.push(0); // count = 0 (must not panic or alter bytes)
    assert_eq!(apply_aps_n64(&n64_base, &aps).unwrap(), n64_base);

    // 2. APS GBA wrong src_crc16 / tgt_crc16 rejection
    let gba_base = vec![0x22u8; 65536];
    let gba_src_crc = crc16_ccitt_false(&gba_base);
    let mut bad_aps_gba = Vec::from(*b"APS1");
    bad_aps_gba.extend_from_slice(&(gba_base.len() as u32).to_le_bytes());
    bad_aps_gba.extend_from_slice(&(gba_base.len() as u32).to_le_bytes());
    bad_aps_gba.extend_from_slice(&0u32.to_le_bytes());
    bad_aps_gba.extend_from_slice(&(gba_src_crc ^ 1).to_le_bytes());
    bad_aps_gba.extend_from_slice(&gba_src_crc.to_le_bytes());
    bad_aps_gba.extend_from_slice(&vec![0u8; 65536]);
    assert!(apply_aps_gba(&gba_base, &bad_aps_gba).is_err());

    // 3. RUP revert (feeding patched target returns base!) and wrong-ROM MD5 error
    let r_base = b"ALPHA_BETA_GAMMA".to_vec();
    let r_tgt = b"ALPHA_XXXX_GAMMA_EXTRA".to_vec();
    let mut rup = Vec::from(*b"NINJA2");
    rup.resize(2048, 0);
    rup.push(0x01);
    encode_rup_vlv(1, &mut rup);
    rup.push(b'a');
    rup.push(3);
    encode_rup_vlv(r_base.len() as u64, &mut rup);
    encode_rup_vlv(r_tgt.len() as u64, &mut rup);
    rup.extend_from_slice(&md5_digest(&r_base));
    rup.extend_from_slice(&md5_digest(&r_tgt));
    rup.push(b'A');
    let tail = b"_EXTRA";
    encode_rup_vlv(tail.len() as u64, &mut rup);
    rup.extend(tail.iter().map(|&b| b ^ 0xFF));
    rup.push(0x02);
    encode_rup_vlv(6, &mut rup);
    encode_rup_vlv(4, &mut rup);
    for (&a, &b) in b"BETA".iter().zip(b"XXXX".iter()) {
        rup.push(a ^ b);
    }
    rup.push(0x00);

    let forward = apply_rup(&r_base, &rup).unwrap();
    assert_eq!(forward, r_tgt);
    // Feeding target to RUP reverts back to r_base!
    assert_eq!(apply_rup(&r_tgt, &rup).unwrap(), r_base);
    // Feeding unrelated data fails MD5 validation cleanly
    assert!(apply_rup(b"WRONG_BASE_ROM!!", &rup).is_err());
}

fn build_bps_replace_prefix(base: &[u8], prefix: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut target = base.to_vec();
    target[..prefix.len()].copy_from_slice(prefix);
    let mut bps = Vec::from(*b"BPS1");
    encode_bps_vlq(base.len() as u64, &mut bps);
    encode_bps_vlq(target.len() as u64, &mut bps);
    encode_bps_vlq(0, &mut bps);
    encode_bps_vlq((((prefix.len() - 1) as u64) << 2) | 1, &mut bps);
    bps.extend_from_slice(prefix);
    if base.len() > prefix.len() {
        encode_bps_vlq(((base.len() - prefix.len() - 1) as u64) << 2, &mut bps);
    }
    bps.extend_from_slice(&crc32(base).to_le_bytes());
    bps.extend_from_slice(&crc32(&target).to_le_bytes());
    let pcrc = crc32(&bps);
    bps.extend_from_slice(&pcrc.to_le_bytes());
    (bps, target)
}

#[test]
fn smc512_header_auto_strip_auto_add_and_manual_ips_toggles() {
    let clean_snes = vec![0xAAu8; 0x8000]; // 32 KiB headerless LoROM
    let mut headered_snes = vec![0x00u8; 512];
    headered_snes.extend_from_slice(&clean_snes);

    // 1. Patch targets headerless ROM, user provides a 512B headered `.smc` -> Auto strips header!
    let (bps_clean, expected_clean) = build_bps_replace_prefix(&clean_snes, b"NOINTRO!");
    let prev1 = preview_patch(&headered_snes, "Chrono Trigger.smc", &bps_clean, "fix.bps");
    assert!(prev1.supported);
    assert!(prev1.base_has_smc_header);
    assert_eq!(prev1.applied_header_mode, HeaderMode::StripSmc512);
    assert_eq!(
        prev1.expected_output_bytes,
        Some(expected_clean.len() as u64)
    );
    let (out1, mode1) = apply_patch_with_header(
        &headered_snes,
        "Chrono Trigger.smc",
        &bps_clean,
        HeaderMode::Auto,
    )
    .unwrap();
    assert_eq!(mode1, HeaderMode::StripSmc512);
    assert_eq!(out1, expected_clean);

    // 2. Patch targets headered (+512B zero SMC header) ROM, user provides clean `.sfc` -> Auto adds temporarily & strips output!
    let mut expected_headered = vec![0u8; 512];
    expected_headered.extend_from_slice(&clean_snes);
    expected_headered[512..516].copy_from_slice(b"SMC!");
    let mut bps_hdr = Vec::from(*b"BPS1");
    encode_bps_vlq(headered_snes.len() as u64, &mut bps_hdr);
    encode_bps_vlq(expected_headered.len() as u64, &mut bps_hdr);
    encode_bps_vlq(0, &mut bps_hdr);
    encode_bps_vlq(511 << 2, &mut bps_hdr); // SourceRead 512 header bytes
    encode_bps_vlq((3 << 2) | 1, &mut bps_hdr); // TargetRead 4 ("SMC!")
    bps_hdr.extend_from_slice(b"SMC!");
    encode_bps_vlq(((clean_snes.len() - 4 - 1) as u64) << 2, &mut bps_hdr);
    bps_hdr.extend_from_slice(&crc32(&headered_snes).to_le_bytes());
    bps_hdr.extend_from_slice(&crc32(&expected_headered).to_le_bytes());
    let hp_crc = crc32(&bps_hdr);
    bps_hdr.extend_from_slice(&hp_crc.to_le_bytes());

    let prev2 = preview_patch(&clean_snes, "Chrono Trigger.sfc", &bps_hdr, "old_hack.bps");
    assert!(prev2.supported);
    assert!(!prev2.base_has_smc_header);
    assert_eq!(prev2.applied_header_mode, HeaderMode::AddSmc512);
    assert_eq!(prev2.expected_output_bytes, Some(clean_snes.len() as u64));
    let (out2, mode2) = apply_patch_with_header(
        &clean_snes,
        "Chrono Trigger.sfc",
        &bps_hdr,
        HeaderMode::Auto,
    )
    .unwrap();
    assert_eq!(mode2, HeaderMode::AddSmc512);
    assert_eq!(out2, expected_headered[512..]);

    // 3. IPS warns when base has SMC header and honors explicit StripSmc512 / AddSmc512
    let mut ips = Vec::from(*b"PATCH");
    ips.extend_from_slice(&[0x00, 0x02, 0x00, 0x00, 0x03, b'H', b'D', b'R']);
    ips.extend_from_slice(b"EOF");
    let ips_auto = preview_patch(&headered_snes, "game.smc", &ips, "tr.ips");
    assert!(ips_auto.header_note.is_some());
    let (ips_add, _) =
        apply_patch_with_header(&clean_snes, "game.sfc", &ips, HeaderMode::AddSmc512).unwrap();
    assert_eq!(&ips_add[0..3], b"HDR");
    let mut ips_unhdr = Vec::from(*b"PATCH");
    ips_unhdr.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x03, b'C', b'L', b'N']);
    ips_unhdr.extend_from_slice(b"EOF");
    let (ips_strip, _) = apply_patch_with_header(
        &headered_snes,
        "game.smc",
        &ips_unhdr,
        HeaderMode::StripSmc512,
    )
    .unwrap();
    assert_eq!(ips_strip.len(), clean_snes.len());
    assert_eq!(&ips_strip[0..3], b"CLN");
}

#[test]
fn ppf_has_undo_and_multi_patch_chain() {
    // 1. ppf_has_undo detection
    let mut ppf3_no = vec![b'P', b'P', b'F', b'3', b'0', 0x02];
    ppf3_no.resize(60, 0);
    assert!(!ppf_has_undo(&ppf3_no));
    let mut ppf3_yes = ppf3_no.clone();
    ppf3_yes[58] = 1;
    assert!(ppf_has_undo(&ppf3_yes));
    let prev_ppf = preview_patch(b"01234567", "disc.bin", &ppf3_yes, "undo.ppf");
    assert!(prev_ppf.can_undo);

    // 2. 3-step sequential chain: BPS -> IPS -> xdelta (VCDIFF)
    let base = b"0123456789ABCDEF".to_vec();
    let (bps1, after_bps) = build_bps_replace_prefix(&base, b"STEP1");
    assert_eq!(&after_bps[0..5], b"STEP1");

    let mut ips2 = Vec::from(*b"PATCH");
    ips2.extend_from_slice(&[0x00, 0x00, 0x06, 0x00, 0x04, b'S', b'T', b'P', b'2']);
    ips2.extend_from_slice(b"EOF");

    // Step 3 (xdelta): VCD_SOURCE copy 10 from after_ips + ADD "!END" (target len = 14)
    let mut xd3 = vec![0xD6, 0xC3, 0xC4, 0x00, 0x00, 0x01]; // VCD_SOURCE
    encode_vcd_varint(16, &mut xd3);
    encode_vcd_varint(0, &mut xd3);
    let inst3 = vec![26u8, 5u8]; // COPY(10, mode 0=SELF -> opcode 19+(10-3)=26), ADD(4 -> opcode 5)
    let addr3 = vec![0u8];
    let data3 = b"!END";
    let mut wb3 = Vec::new();
    encode_vcd_varint(14, &mut wb3);
    wb3.push(0);
    encode_vcd_varint(data3.len() as u64, &mut wb3);
    encode_vcd_varint(inst3.len() as u64, &mut wb3);
    encode_vcd_varint(addr3.len() as u64, &mut wb3);
    wb3.extend_from_slice(data3);
    wb3.extend_from_slice(&inst3);
    wb3.extend_from_slice(&addr3);
    encode_vcd_varint(wb3.len() as u64, &mut xd3);
    xd3.extend_from_slice(&wb3);

    let chain_prev = preview_patch_chain(
        &base,
        "game.sfc",
        &[
            (&bps1, "1_translation.bps", HeaderMode::Auto),
            (&ips2, "2_qol_fix.ips", HeaderMode::Auto),
            (&xd3, "3_epilogue.xdelta", HeaderMode::Auto),
        ],
    );
    assert!(chain_prev.all_supported);
    assert_eq!(chain_prev.steps.len(), 3);
    assert_eq!(chain_prev.expected_output_bytes, Some(14));

    let (final_bytes, step_meta) = apply_patch_chain(
        &base,
        "game.sfc",
        &[
            (&bps1, "1_translation.bps", HeaderMode::Auto),
            (&ips2, "2_qol_fix.ips", HeaderMode::Auto),
            (&xd3, "3_epilogue.xdelta", HeaderMode::Auto),
        ],
    )
    .unwrap();
    assert_eq!(step_meta.len(), 3);
    assert_eq!(&final_bytes, b"STEP15STP2!END");

    // 3. Invalid step 2 fails cleanly and blocks step 3
    let bad_prev = preview_patch_chain(
        &base,
        "game.sfc",
        &[
            (&bps1, "1_ok.bps", HeaderMode::Auto),
            (b"GARBAGE_PATCH", "2_bad.ips", HeaderMode::Auto),
            (&xd3, "3_blocked.xdelta", HeaderMode::Auto),
        ],
    );
    assert!(!bad_prev.all_supported);
    assert!(bad_prev.steps[0].supported);
    assert!(!bad_prev.steps[1].supported);
    assert!(!bad_prev.steps[2].supported);
    assert!(bad_prev.warning.unwrap().contains("Step 2"));
}

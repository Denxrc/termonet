use super::*;
use std::io::Cursor;
use std::path::Path;

fn make_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let len = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(fourcc);
    out.extend_from_slice(payload);
    out
}

fn make_full_box(fourcc: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + payload.len());
    body.push(version);
    body.extend_from_slice(&flags.to_be_bytes()[1..4]);
    body.extend_from_slice(payload);
    make_box(fourcc, &body)
}

fn make_visual_sample_entry(fourcc: &[u8; 4], w: u16, h: u16, child_box: &[u8]) -> Vec<u8> {
    let mut body = vec![0u8; 78];
    body[6..8].copy_from_slice(&1u16.to_be_bytes()); // data_reference_index = 1
    body[24..26].copy_from_slice(&w.to_be_bytes());
    body[26..28].copy_from_slice(&h.to_be_bytes());
    body[74..76].copy_from_slice(&24u16.to_be_bytes()); // depth
    body[76..78].copy_from_slice(&(-1i16).to_be_bytes());
    body.extend_from_slice(child_box);
    make_box(fourcc, &body)
}

fn make_hdlr_vide() -> Vec<u8> {
    let mut body = vec![0u8; 24];
    body[4..8].copy_from_slice(b"vide");
    make_full_box(b"hdlr", 0, 0, &body)
}

fn make_tkhd(w: u16, h: u16) -> Vec<u8> {
    let mut body = vec![0u8; 80];
    body[8..12].copy_from_slice(&1u32.to_be_bytes()); // track_id = 1
    body[72..74].copy_from_slice(&w.to_be_bytes());
    body[76..78].copy_from_slice(&h.to_be_bytes());
    make_full_box(b"tkhd", 0, 3, &body)
}

fn build_classic_mp4(
    codec_fourcc: &[u8; 4],
    config_box: &[u8],
    sample_payload: &[u8],
    use_co64: bool,
    use_largesize_mdat: bool,
) -> Vec<u8> {
    let ftyp = make_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
    let entry = make_visual_sample_entry(codec_fourcc, 128, 72, config_box);
    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&entry);
    let stsd = make_full_box(b"stsd", 0, 0, &stsd_body);

    let mut stsc_body = Vec::new();
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // samples_per_chunk
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // sdi
    let stsc = make_full_box(b"stsc", 0, 0, &stsc_body);

    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&(sample_payload.len() as u32).to_be_bytes());
    stsz_body.extend_from_slice(&1u32.to_be_bytes()); // sample_count = 1
    let stsz = make_full_box(b"stsz", 0, 0, &stsz_body);

    let make_moov_with_offset = |chunk_off: u64| {
        let chunk_box = if use_co64 {
            let mut b = Vec::new();
            b.extend_from_slice(&1u32.to_be_bytes());
            b.extend_from_slice(&chunk_off.to_be_bytes());
            make_full_box(b"co64", 0, 0, &b)
        } else {
            let mut b = Vec::new();
            b.extend_from_slice(&1u32.to_be_bytes());
            b.extend_from_slice(&(chunk_off as u32).to_be_bytes());
            make_full_box(b"stco", 0, 0, &b)
        };
        let mut stbl_body = Vec::new();
        stbl_body.extend_from_slice(&stsd);
        stbl_body.extend_from_slice(&stsc);
        stbl_body.extend_from_slice(&stsz);
        stbl_body.extend_from_slice(&chunk_box);
        let stbl = make_box(b"stbl", &stbl_body);
        let minf = make_box(b"minf", &stbl);
        let mut mdia_body = make_hdlr_vide();
        mdia_body.extend_from_slice(&minf);
        let mdia = make_box(b"mdia", &mdia_body);
        let mut trak_body = make_tkhd(128, 72);
        trak_body.extend_from_slice(&mdia);
        let trak = make_box(b"trak", &trak_body);
        make_box(b"moov", &trak)
    };

    let placeholder_moov = make_moov_with_offset(0);
    let mdat_header_len = if use_largesize_mdat { 16 } else { 8 };
    let sample_offset = (ftyp.len() + placeholder_moov.len() + mdat_header_len) as u64;
    let moov = make_moov_with_offset(sample_offset);

    let mut out = Vec::new();
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&moov);
    if use_largesize_mdat {
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(b"mdat");
        out.extend_from_slice(&((16 + sample_payload.len()) as u64).to_be_bytes());
        out.extend_from_slice(sample_payload);
    } else {
        out.extend_from_slice(&make_box(b"mdat", sample_payload));
    }
    out
}

#[test]
fn test_mp4_parses_avc1_avc3_hvc1_hev1_vp09_av01_extradata_and_stco_samples() {
    let cases: [(&[u8; 4], Vec<u8>); 6] = [
        (b"avc1", make_box(b"avcC", b"\x01\x42\x00\x1e")),
        (b"avc3", make_box(b"avcC", b"\x01\x64\x00\x1f")),
        (b"hvc1", make_box(b"hvcC", b"\x01\x01\x60\x00")),
        (b"hev1", make_box(b"hvcC", b"\x01\x02\x60\x00")),
        (b"vp09", make_full_box(b"vpcC", 1, 0, b"\x00\x08\x00\x00")),
        (b"av01", make_box(b"av1C", b"\x81\x04\x0c\x00\x0a\x0b")),
    ];
    let payload = b"\x00\x00\x00\x04TEST";
    for (fourcc, cfg) in cases {
        let bytes = build_classic_mp4(fourcc, &cfg, payload, false, false);
        let len = bytes.len() as u64;
        let mut demuxer = Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("test.mp4")).unwrap();
        assert_eq!(demuxer.track().width, Some(128));
        assert_eq!(demuxer.track().height, Some(72));
        match (fourcc, &demuxer.track().codec) {
            (b"avc1", VideoCodec::H264 { avcc }) => assert_eq!(avcc, b"\x01\x42\x00\x1e"),
            (b"avc3", VideoCodec::H264 { avcc }) => assert_eq!(avcc, b"\x01\x64\x00\x1f"),
            (b"hvc1", VideoCodec::Hevc { hvcc }) => assert_eq!(hvcc, b"\x01\x01\x60\x00"),
            (b"hev1", VideoCodec::Hevc { hvcc }) => assert_eq!(hvcc, b"\x01\x02\x60\x00"),
            (b"vp09", VideoCodec::Vp9) => {}
            (b"av01", VideoCodec::Av1 { config_obus }) => assert_eq!(config_obus, b"\x0a\x0b"),
            other => panic!("unexpected codec mapping: {other:?}"),
        }
        let s1 = demuxer.next_sample(1024).unwrap().unwrap();
        assert_eq!(s1, payload);
        assert!(demuxer.next_sample(1024).unwrap().is_none());
    }
}

#[test]
fn test_mp4_parses_64bit_largesize_box_and_co64_chunk_offsets() {
    let cfg = make_box(b"avcC", b"\x01\x42\x00\x1e");
    let payload = b"CO64_SAMPLE_DATA";
    let bytes = build_classic_mp4(b"avc1", &cfg, payload, true, true);
    let len = bytes.len() as u64;
    let mut demuxer = Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("large.mp4")).unwrap();
    let s1 = demuxer.next_sample(1024).unwrap().unwrap();
    assert_eq!(s1, payload);
}

#[test]
fn test_mp4_parses_fragmented_moof_tfhd_trun_with_data_offset_and_defaults() {
    let ftyp = make_box(b"ftyp", b"iso5\x00\x00\x02\x00iso5");
    let cfg = make_box(b"avcC", b"\x01\x64\x00\x1f");
    let entry = make_visual_sample_entry(b"avc1", 64, 64, &cfg);
    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&entry);
    let stsd = make_full_box(b"stsd", 0, 0, &stsd_body);
    let empty_tbl = make_full_box(b"stco", 0, 0, &0u32.to_be_bytes());
    let mut stbl_body = stsd;
    stbl_body.extend_from_slice(&empty_tbl);
    let stbl = make_box(b"stbl", &stbl_body);
    let minf = make_box(b"minf", &stbl);
    let mut mdia_body = make_hdlr_vide();
    mdia_body.extend_from_slice(&minf);
    let mdia = make_box(b"mdia", &mdia_body);
    let mut trak_body = make_tkhd(64, 64);
    trak_body.extend_from_slice(&mdia);
    let trak = make_box(b"trak", &trak_body);

    let mut trex_body = Vec::new();
    trex_body.extend_from_slice(&1u32.to_be_bytes());
    trex_body.extend_from_slice(&1u32.to_be_bytes());
    trex_body.extend_from_slice(&1000u32.to_be_bytes());
    trex_body.extend_from_slice(&6u32.to_be_bytes());
    trex_body.extend_from_slice(&0u32.to_be_bytes());
    let mvex = make_box(b"mvex", &make_full_box(b"trex", 0, 0, &trex_body));
    let mut moov_body = trak;
    moov_body.extend_from_slice(&mvex);
    let moov = make_box(b"moov", &moov_body);

    // Case A: default-base-is-moof (0x020000) + tfhd default-sample-size-present (0x10)
    // + trun data-offset-present (0x01) relative to moof start, no per-sample sizes!
    let sample_a = b"FRAG_A12";
    let mut tfhd_a_body = Vec::new();
    tfhd_a_body.extend_from_slice(&1u32.to_be_bytes());
    tfhd_a_body.extend_from_slice(&(sample_a.len() as u32).to_be_bytes());
    let tfhd_a = make_full_box(b"tfhd", 0, 0x02_0010, &tfhd_a_body);

    let build_moof_a = |data_off: i32| {
        let mut trun_body = Vec::new();
        trun_body.extend_from_slice(&1u32.to_be_bytes());
        trun_body.extend_from_slice(&data_off.to_be_bytes());
        let trun = make_full_box(b"trun", 0, 0x00_0001, &trun_body);
        let mut traf_body = tfhd_a.clone();
        traf_body.extend_from_slice(&trun);
        make_box(b"traf", &traf_body)
    };
    let placeholder_moof = make_box(b"moof", &build_moof_a(0));
    let data_offset_a = (placeholder_moof.len() + 8) as i32;
    let moof_a = make_box(b"moof", &build_moof_a(data_offset_a));
    let mdat_a = make_box(b"mdat", sample_a);

    let mut bytes_a = Vec::new();
    bytes_a.extend_from_slice(&ftyp);
    bytes_a.extend_from_slice(&moov);
    bytes_a.extend_from_slice(&moof_a);
    bytes_a.extend_from_slice(&mdat_a);

    let len_a = bytes_a.len() as u64;
    let mut dmx_a = Mp4Demuxer::open(Cursor::new(bytes_a), len_a, Path::new("frag_a.mp4")).unwrap();
    assert_eq!(dmx_a.next_sample(1024).unwrap().unwrap(), sample_a);

    // Case B: tfhd base-data-offset-present (0x000001) + trex default_sample_size (6 bytes)
    // + trun sample-size-present (0x000200) overriding trex.
    let sample_b = b"FRAG_B_99";
    let prefix_len = ftyp.len() + moov.len();
    let build_moof_b = |base_off: u64| {
        let mut tfhd_b_body = Vec::new();
        tfhd_b_body.extend_from_slice(&1u32.to_be_bytes());
        tfhd_b_body.extend_from_slice(&base_off.to_be_bytes());
        let tfhd_b = make_full_box(b"tfhd", 0, 0x00_0001, &tfhd_b_body);
        let mut trun_b_body = Vec::new();
        trun_b_body.extend_from_slice(&1u32.to_be_bytes());
        trun_b_body.extend_from_slice(&(sample_b.len() as u32).to_be_bytes());
        let trun_b = make_full_box(b"trun", 0, 0x00_0200, &trun_b_body);
        let mut traf_b = tfhd_b;
        traf_b.extend_from_slice(&trun_b);
        make_box(b"traf", &traf_b)
    };
    let placeholder_moof_b = make_box(b"moof", &build_moof_b(0));
    let mdat_b_payload_off = (prefix_len + placeholder_moof_b.len() + 8) as u64;
    let moof_b = make_box(b"moof", &build_moof_b(mdat_b_payload_off));
    let mdat_b = make_box(b"mdat", sample_b);

    let mut bytes_b = Vec::new();
    bytes_b.extend_from_slice(&ftyp);
    bytes_b.extend_from_slice(&moov);
    bytes_b.extend_from_slice(&moof_b);
    bytes_b.extend_from_slice(&mdat_b);

    let len_b = bytes_b.len() as u64;
    let mut dmx_b = Mp4Demuxer::open(Cursor::new(bytes_b), len_b, Path::new("frag_b.mp4")).unwrap();
    assert_eq!(dmx_b.next_sample(1024).unwrap().unwrap(), sample_b);
}

#[test]
fn test_mp4_rejects_unsupported_codec_with_fourcc_name() {
    let bytes = build_classic_mp4(b"mp4v", &[], b"1234", false, false);
    let len = bytes.len() as u64;
    let err = Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("legacy.mp4")).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("mp4v"),
        "Expected unsupported codec FourCC in error, got: {msg}"
    );
}

#[test]
fn test_mp4_rejects_malformed_box_sizes_zero_overflow_and_deep_nesting() {
    let bad_small = b"\x00\x00\x00\x04ftyp";
    assert!(
        Mp4Demuxer::open(
            Cursor::new(bad_small),
            bad_small.len() as u64,
            Path::new("bad.mp4")
        )
        .is_err()
    );

    let mut bad_large = Vec::new();
    bad_large.extend_from_slice(&1u32.to_be_bytes());
    bad_large.extend_from_slice(b"moov");
    bad_large.extend_from_slice(&u64::MAX.to_be_bytes());
    assert!(
        Mp4Demuxer::open(
            Cursor::new(&bad_large),
            bad_large.len() as u64,
            Path::new("bad_large.mp4")
        )
        .is_err()
    );

    let mut nested = make_box(b"free", b"");
    for _ in 0..20 {
        nested = make_box(b"moov", &nested);
    }
    assert!(
        Mp4Demuxer::open(
            Cursor::new(&nested),
            nested.len() as u64,
            Path::new("deep.mp4")
        )
        .is_err()
    );
}

#[test]
fn test_mp4_streaming_large_tables_and_partition_point_stsc() {
    let ftyp = make_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
    let cfg = make_box(b"avcC", b"\x01\x42\x00\x1e");
    let entry = make_visual_sample_entry(b"avc1", 64, 64, &cfg);
    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&entry);
    let stsd = make_full_box(b"stsd", 0, 0, &stsd_body);

    let mut stsc_body = Vec::new();
    stsc_body.extend_from_slice(&3u32.to_be_bytes());
    for (first, spc) in [(1u32, 2u32), (3u32, 1u32), (5u32, 3u32)] {
        stsc_body.extend_from_slice(&first.to_be_bytes());
        stsc_body.extend_from_slice(&spc.to_be_bytes());
        stsc_body.extend_from_slice(&1u32.to_be_bytes());
    }
    let stsc = make_full_box(b"stsc", 0, 0, &stsc_body);

    let stsz_count = 1000u32;
    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&0u32.to_be_bytes());
    stsz_body.extend_from_slice(&stsz_count.to_be_bytes());
    for i in 0..stsz_count {
        stsz_body.extend_from_slice(&(16 + (i % 8)).to_be_bytes());
    }
    let stsz = make_full_box(b"stsz", 0, 0, &stsz_body);

    let stco_count = 500u32;
    let mut stco_body = Vec::new();
    stco_body.extend_from_slice(&stco_count.to_be_bytes());
    for i in 0..stco_count {
        stco_body.extend_from_slice(&(1024 + i * 128).to_be_bytes());
    }
    let stco = make_full_box(b"stco", 0, 0, &stco_body);

    let mut stbl_body = stsd;
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&stco);
    let stbl = make_box(b"stbl", &stbl_body);
    let minf = make_box(b"minf", &stbl);
    let mut mdia_body = make_hdlr_vide();
    mdia_body.extend_from_slice(&minf);
    let mdia = make_box(b"mdia", &mdia_body);
    let mut trak_body = make_tkhd(64, 64);
    trak_body.extend_from_slice(&mdia);
    let moov = make_box(b"moov", &make_box(b"trak", &trak_body));

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&ftyp);
    bytes.extend_from_slice(&moov);
    // Append a deliberately truncated trailing box after moov; early stop must ignore it.
    bytes.extend_from_slice(b"\x00\x00\x01\x00free");

    let len = bytes.len() as u64;
    let demuxer = Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("stream.mp4")).unwrap();
    assert_eq!(demuxer.track.samples.len(), MAX_STBL_SAMPLES);
    // Chunk 1 has 2 samples (16, 17); chunk 2 has 2 samples (18, 19); chunk 3 has 1 sample (20).
    assert_eq!(demuxer.track.samples[0], (1024, 16));
    assert_eq!(demuxer.track.samples[1], (1040, 17));
    assert_eq!(demuxer.track.samples[2], (1152, 18));
    assert_eq!(demuxer.track.samples[3], (1168 + 2, 19));
    assert_eq!(demuxer.track.samples[4], (1280, 20));
}

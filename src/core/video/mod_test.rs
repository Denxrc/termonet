use super::*;
use crate::core::image::{EXTRACTION_SIZE, load_and_preprocess_image};
use crate::core::palette::{GeneratedPalette, PaletteOptions};
use rusty_vp9::{Vp9Encoder, Vp9EncoderConfig};

// Valid 16x16 H.264 Annex-B (SPS + PPS + IDR slice) and HEVC Annex-B (VPS + SPS + PPS + IDR).
const H264_16X16_ANNEXB: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x0a, 0xac, 0xd9, 0x5e, 0x84, 0x00, 0x00, 0x03, 0x00,
    0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x48, 0x96, 0x58, 0x00, 0x00, 0x00, 0x01, 0x68, 0xeb,
    0xe3, 0xcb, 0x22, 0xc0, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x00, 0x2b, 0xff, 0xfe, 0xd8, 0xe7,
    0xf3, 0x2c, 0x93, 0x97, 0x7a, 0xb7, 0xe8, 0x34, 0xda, 0x44, 0xbd,
];
const HEVC_16X16_ANNEXB: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00,
    0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x98, 0x09, 0x00, 0x00, 0x00, 0x01,
    0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x1e, 0xa0, 0x88, 0x45, 0x96, 0x56, 0x6a, 0xbc, 0xae, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00,
    0x08, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x40, 0x00, 0x00, 0x00, 0x01, 0x44, 0x01, 0xc1, 0x73, 0xd0,
    0x89, 0x00, 0x00, 0x01, 0x28, 0x01, 0xaf, 0x1d, 0x80, 0xf0, 0x0e, 0x08, 0xff, 0x89, 0x79, 0xf7,
    0xea, 0x16, 0x58, 0x78,
];

fn ebml_vint(len: usize) -> Vec<u8> {
    if len < 0x7f {
        vec![0x80 | (len as u8)]
    } else if len < 0x3fff {
        vec![0x40 | ((len >> 8) as u8), (len & 0xff) as u8]
    } else {
        let v = len as u32;
        vec![
            0x10,
            ((v >> 24) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        ]
    }
}

fn ebml_elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::from(id);
    out.extend_from_slice(&ebml_vint(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn ebml_uint(id: &[u8], val: u64) -> Vec<u8> {
    let bytes = val.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(7);
    ebml_elem(id, &bytes[start..])
}

fn wrap_mkv(doc_type: &str, codec_id: &str, packet: &[u8], width: u64, height: u64) -> Vec<u8> {
    let mut ebml_body = Vec::new();
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x86], 1));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF7], 1));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF2], 4));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF3], 8));
    ebml_body.extend_from_slice(&ebml_elem(&[0x42, 0x82], doc_type.as_bytes()));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x87], 4));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x85], 2));

    let mut info_body = Vec::new();
    info_body.extend_from_slice(&ebml_elem(&[0x4D, 0x80], b"termonet"));
    info_body.extend_from_slice(&ebml_elem(&[0x57, 0x41], b"termonet"));

    let mut video_settings = Vec::new();
    video_settings.extend_from_slice(&ebml_uint(&[0xB0], width));
    video_settings.extend_from_slice(&ebml_uint(&[0xBA], height));
    let mut track_entry = Vec::new();
    track_entry.extend_from_slice(&ebml_uint(&[0xD7], 1));
    track_entry.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 1));
    track_entry.extend_from_slice(&ebml_uint(&[0x83], 1));
    track_entry.extend_from_slice(&ebml_elem(&[0x86], codec_id.as_bytes()));
    track_entry.extend_from_slice(&ebml_elem(&[0xE0], &video_settings));

    let mut cluster_body = Vec::new();
    cluster_body.extend_from_slice(&ebml_uint(&[0xE7], 0));
    let mut blk = vec![0x81, 0x00, 0x00, 0x80];
    blk.extend_from_slice(packet);
    cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &blk));

    let mut segment_body = Vec::new();
    segment_body.extend_from_slice(&ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body));
    segment_body.extend_from_slice(&ebml_elem(
        &[0x16, 0x54, 0xAE, 0x6B],
        &ebml_elem(&[0xAE], &track_entry),
    ));
    segment_body.extend_from_slice(&ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &cluster_body));

    let mut out = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_body);
    out.extend_from_slice(&ebml_elem(&[0x18, 0x53, 0x80, 0x67], &segment_body));
    out
}

fn temp_test_dir(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("termonet_video_test_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn encode_vp9_keyframe(width: u32, height: u32) -> Vec<u8> {
    let mut enc = Vp9Encoder::default();
    enc.configure(&Vp9EncoderConfig {
        crf: Some(20),
        speed: Some(6),
        ..Default::default()
    })
    .expect("configure Vp9Encoder");
    let y = vec![140u8; (width * height) as usize];
    let cw = width.div_ceil(2) as usize;
    let ch = height.div_ceil(2) as usize;
    let u = vec![90u8; cw * ch];
    let v = vec![210u8; cw * ch];
    enc.push_frame([&y, &u, &v], [width as usize, cw, cw], width, height)
        .expect("push VP9 frame");
    enc.flush();
    enc.next_packet().expect("encoded VP9 keyframe").data
}

#[test]
fn test_video_end_to_end_pipeline_generates_palette() {
    let dir = temp_test_dir("e2e");
    let webm_path = dir.join("wallpaper.webm");
    let vp9_pkt = encode_vp9_keyframe(160, 96);
    let webm = wrap_mkv("webm", "V_VP9", &vp9_pkt, 160, 96);
    std::fs::write(&webm_path, webm).expect("write webm");

    let img = load_and_preprocess_image(&webm_path).expect("video -> DynamicImage");
    assert!(img.width() <= EXTRACTION_SIZE && img.height() <= EXTRACTION_SIZE);
    assert!(img.width() > 0 && img.height() > 0);

    let (_palette, candidates) =
        GeneratedPalette::from_image_path_with_candidates(&webm_path, PaletteOptions::default())
            .expect("video -> GeneratedPalette");
    assert!(!candidates.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_video_decodes_h264_and_hevc_mkv_first_frames() {
    let dir = temp_test_dir("h264_hevc");

    let h264_mkv = dir.join("clip_h264.mkv");
    std::fs::write(
        &h264_mkv,
        wrap_mkv("matroska", "V_MPEG4/ISO/AVC", H264_16X16_ANNEXB, 16, 16),
    )
    .unwrap();
    let h264_img = decode_first_video_frame(&h264_mkv).expect("decode H.264 MKV frame");
    assert_eq!((h264_img.width(), h264_img.height()), (16, 16));

    let hevc_mkv = dir.join("clip_hevc.mkv");
    std::fs::write(
        &hevc_mkv,
        wrap_mkv("matroska", "V_MPEGH/ISO/HEVC", HEVC_16X16_ANNEXB, 16, 16),
    )
    .unwrap();
    let hevc_img = decode_first_video_frame(&hevc_mkv).expect("decode HEVC MKV frame");
    assert_eq!((hevc_img.width(), hevc_img.height()), (16, 16));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_video_rejects_empty_truncated_and_disguised_mp4() {
    let dir = temp_test_dir("neg");

    let empty = dir.join("empty.mp4");
    std::fs::write(&empty, []).unwrap();
    assert!(decode_first_video_frame(&empty).is_err());

    let truncated = dir.join("truncated.mp4");
    std::fs::write(&truncated, b"\x00\x00\x00\x18ftypisom\x00\x00").unwrap();
    assert!(decode_first_video_frame(&truncated).is_err());

    // Valid PNG disguised with `.mp4` extension must fail MP4/MKV parsing without panic.
    let disguised = dir.join("disguised.mp4");
    std::fs::write(&disguised, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
    assert!(decode_first_video_frame(&disguised).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_video_rejects_oversized_track_dimensions_before_decode() {
    let dir = temp_test_dir("bomb");
    let path = dir.join("bomb.webm");
    let webm = wrap_mkv(
        "webm",
        "V_VP9",
        &encode_vp9_keyframe(16, 16),
        30_000,
        30_000,
    );
    std::fs::write(&path, webm).unwrap();
    let err = decode_first_video_frame(&path).unwrap_err();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        err.to_string().contains("dimension") || err.to_string().contains("exceed"),
        "Expected dimension guard error, got: {err}"
    );
}

#[test]
fn test_vp9_rejects_oversized_packet_before_decoder() {
    let dir = temp_test_dir("oversized");
    let path = dir.join("oversized.webm");
    let webm = wrap_mkv("webm", "V_VP9", &[0u8; 64], 32, 32);
    std::fs::write(&path, webm).unwrap();

    let err = validate_vp9_packet_bounds(
        &vec![0u8; MAX_VIDEO_PACKET_BYTES + 16],
        &path.display().to_string(),
    )
    .unwrap_err();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        err.to_string().contains("exceeds") || err.to_string().contains("packet"),
        "Expected packet size guard error, got: {err}"
    );
}

#[test]
fn test_hvcc_to_annexb_bounds_checked() {
    // Short buffer (< 23 bytes)
    assert!(hvcc_to_annexb_param_sets(&[1; 10]).is_err());
    // Truncated array count claiming 1 array with no remaining bytes
    let mut truncated_arrays = vec![0u8; 23];
    truncated_arrays[21] = 0xff; // nal_length_size = 4
    truncated_arrays[22] = 1; // numOfArrays = 1
    assert!(hvcc_to_annexb_param_sets(&truncated_arrays).is_err());
    // Truncated NAL sample length
    assert!(hvcc_sample_to_annexb(&[0, 0, 0, 10, 1, 2], 4).is_err());
}

#[test]
fn test_hevc_odd_dimension_crop_uses_div_ceil_chroma() {
    use rusty_h265::frame::{Picture, Plane};

    let mut pic = Picture {
        planes: [Plane::new(8, 8), Plane::new(4, 4), Plane::new(4, 4)],
        bit_depth_luma: 8,
        bit_depth_chroma: 8,
        chroma_format_idc: 1,
        crop: (0, 0, 3, 3),
        poc: 0,
        motion16: Vec::new(),
        motion16_w: 0,
    };
    pic.planes[0].data.fill(180);
    pic.planes[1].data.fill(128);
    pic.planes[2].data.fill(128);
    let frame = HevcFrame {
        picture: std::sync::Arc::new(pic),
        poc: 0,
        pts: None,
        width: 3,
        height: 3,
    };
    let img = hevc_frame_to_rgb(&frame, None).expect("odd 3x3 HEVC frame should convert");
    assert_eq!(img.dimensions(), (3, 3));
}

#[test]
fn test_hevc_mixed_luma_chroma_bit_depth_preserves_luma_brightness() {
    use rusty_h265::frame::{Picture, Plane};

    let mut pic = Picture {
        planes: [Plane::new(4, 4), Plane::new(2, 2), Plane::new(2, 2)],
        bit_depth_luma: 8,
        bit_depth_chroma: 10,
        chroma_format_idc: 1,
        crop: (0, 0, 4, 4),
        poc: 0,
        motion16: Vec::new(),
        motion16_w: 0,
    };
    pic.planes[0].data.fill(235);
    pic.planes[1].data.fill(512);
    pic.planes[2].data.fill(512);
    let frame = HevcFrame {
        picture: std::sync::Arc::new(pic),
        poc: 0,
        pts: None,
        width: 4,
        height: 4,
    };
    let img = hevc_frame_to_rgb(&frame, None).expect("mixed 8/10-bit HEVC frame should convert");
    let px = img.get_pixel(0, 0).0;
    assert!(
        px[0] >= 250 && px[1] >= 250 && px[2] >= 250,
        "8-bit luma must not be right-shifted by 10-bit chroma depth, got {px:?}"
    );
}

#[test]
fn test_h264_rejects_oversized_sps_when_container_omits_dimensions() {
    // Baseline H.264 Annex-B SPS (profile=66, level=10, pic_width_in_mbs_minus1=1023,
    // pic_height_in_map_units_minus1=1023 -> 16384x16384 coded frame).
    const OVERSIZED_H264_SPS_ANNEXB: &[u8] = &[
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x0a, 0xda, 0x00, 0x10, 0x00, 0x00, 0x80, 0x19,
    ];

    let nals = parse_h264_annex_b(OVERSIZED_H264_SPS_ANNEXB);
    assert_eq!(nals.len(), 1);
    assert_eq!(nals[0].nal_unit_type, NalUnitType::Sps);
    let err = validate_h264_sps_nal(&nals[0], "bomb.mkv").unwrap_err();
    assert!(
        err.to_string().contains("dimension") || err.to_string().contains("limit"),
        "Expected dimension/limit guard error, got: {err}"
    );

    // Wrap the same SPS in an MKV with omitted PixelWidth/PixelHeight (0, 0).
    let mut ebml_body = Vec::new();
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x86], 1));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF7], 1));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF2], 4));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF3], 8));
    ebml_body.extend_from_slice(&ebml_elem(&[0x42, 0x82], b"matroska"));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x87], 4));
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x85], 2));

    let mut info_body = Vec::new();
    info_body.extend_from_slice(&ebml_elem(&[0x4D, 0x80], b"termonet"));
    info_body.extend_from_slice(&ebml_elem(&[0x57, 0x41], b"termonet"));

    let mut track_entry = Vec::new();
    track_entry.extend_from_slice(&ebml_uint(&[0xD7], 1));
    track_entry.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 1));
    track_entry.extend_from_slice(&ebml_uint(&[0x83], 1));
    track_entry.extend_from_slice(&ebml_elem(&[0x86], b"V_MPEG4/ISO/AVC"));

    let mut cluster_body = Vec::new();
    cluster_body.extend_from_slice(&ebml_uint(&[0xE7], 0));
    let mut blk = vec![0x81, 0x00, 0x00, 0x80];
    blk.extend_from_slice(OVERSIZED_H264_SPS_ANNEXB);
    cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &blk));

    let mut segment_body = Vec::new();
    segment_body.extend_from_slice(&ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body));
    segment_body.extend_from_slice(&ebml_elem(
        &[0x16, 0x54, 0xAE, 0x6B],
        &ebml_elem(&[0xAE], &track_entry),
    ));
    segment_body.extend_from_slice(&ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &cluster_body));

    let mut mkv = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_body);
    mkv.extend_from_slice(&ebml_elem(&[0x18, 0x53, 0x80, 0x67], &segment_body));

    let dir = temp_test_dir("h264_sps_bomb");
    let path = dir.join("sps_bomb.mkv");
    std::fs::write(&path, mkv).unwrap();
    let res = decode_first_video_frame(&path);
    let _ = std::fs::remove_dir_all(&dir);
    let err = res.unwrap_err();
    assert!(
        err.to_string().contains("dimension") || err.to_string().contains("limit"),
        "Expected H.264 SPS dimension guard error, got: {err}"
    );
}

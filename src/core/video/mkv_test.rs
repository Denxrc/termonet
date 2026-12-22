use super::*;
use std::io::Cursor;

fn ebml_vint_size(len: usize) -> Vec<u8> {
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
    out.extend_from_slice(&ebml_vint_size(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn ebml_uint(id: &[u8], val: u64) -> Vec<u8> {
    let bytes = val.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(7);
    ebml_elem(id, &bytes[start..])
}

fn build_minimal_mkv(
    doc_type: &str,
    codec_id: &str,
    codec_private: Option<&[u8]>,
    width: u64,
    height: u64,
    with_audio_packet_first: bool,
    video_payload: &[u8],
) -> Vec<u8> {
    let mut ebml_body = Vec::new();
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x86], 1)); // EBMLVersion
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF7], 1)); // EBMLReadVersion
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF2], 4)); // EBMLMaxIDLength
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF3], 8)); // EBMLMaxSizeLength
    ebml_body.extend_from_slice(&ebml_elem(&[0x42, 0x82], doc_type.as_bytes())); // DocType
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x87], 4)); // DocTypeVersion
    ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x85], 2)); // DocTypeReadVersion
    let ebml_header = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_body);

    let mut info_body = Vec::new();
    info_body.extend_from_slice(&ebml_elem(&[0x4D, 0x80], b"termonet-test"));
    info_body.extend_from_slice(&ebml_elem(&[0x57, 0x41], b"termonet-test"));
    let info = ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body);

    let mut tracks_body = Vec::new();
    if with_audio_packet_first {
        let mut audio_entry = Vec::new();
        audio_entry.extend_from_slice(&ebml_uint(&[0xD7], 1)); // TrackNumber 1
        audio_entry.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 101)); // TrackUID
        audio_entry.extend_from_slice(&ebml_uint(&[0x83], 2)); // TrackType = Audio
        audio_entry.extend_from_slice(&ebml_elem(&[0x86], b"A_OPUS")); // CodecID
        tracks_body.extend_from_slice(&ebml_elem(&[0xAE], &audio_entry));
    }

    let mut video_settings = Vec::new();
    video_settings.extend_from_slice(&ebml_uint(&[0xB0], width));
    video_settings.extend_from_slice(&ebml_uint(&[0xBA], height));
    let mut video_entry = Vec::new();
    video_entry.extend_from_slice(&ebml_uint(&[0xD7], 2)); // TrackNumber 2
    video_entry.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 202));
    video_entry.extend_from_slice(&ebml_uint(&[0x83], 1)); // TrackType = Video
    video_entry.extend_from_slice(&ebml_elem(&[0x86], codec_id.as_bytes()));
    if let Some(priv_data) = codec_private {
        video_entry.extend_from_slice(&ebml_elem(&[0x63, 0xA2], priv_data));
    }
    video_entry.extend_from_slice(&ebml_elem(&[0xE0], &video_settings));
    tracks_body.extend_from_slice(&ebml_elem(&[0xAE], &video_entry));
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &tracks_body);

    let mut cluster_body = Vec::new();
    cluster_body.extend_from_slice(&ebml_uint(&[0xE7], 0)); // Timestamp
    if with_audio_packet_first {
        let mut audio_blk = vec![0x81, 0x00, 0x00, 0x80];
        audio_blk.extend_from_slice(b"audio-noise");
        cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &audio_blk));
    }
    let mut video_blk = vec![0x82, 0x00, 0x00, 0x80];
    video_blk.extend_from_slice(video_payload);
    cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &video_blk));
    let cluster = ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &cluster_body);

    let mut segment_body = Vec::new();
    segment_body.extend_from_slice(&info);
    segment_body.extend_from_slice(&tracks);
    segment_body.extend_from_slice(&cluster);
    let segment = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &segment_body);

    let mut out = ebml_header;
    out.extend_from_slice(&segment);
    out
}

#[test]
fn test_mkv_demuxes_supported_codecs_and_skips_audio_packets() {
    let avcc = [1u8, 66, 0, 10, 0xff, 0xe0, 0x00];
    let hvcc = [1u8; 23];
    let av1c = [0x81u8, 0x04, 0x0c, 0x00, 0x0a, 0x0b];

    type CodecCase<'a> = (&'a str, &'a str, Option<&'a [u8]>, &'a [u8]);
    let cases: &[CodecCase<'_>] = &[
        ("matroska", "V_MPEG4/ISO/AVC", Some(&avcc), b"h264-pkt"),
        ("matroska", "V_MPEGH/ISO/HEVC", Some(&hvcc), b"hevc-pkt"),
        ("webm", "V_VP9", None, b"vp9-pkt"),
        ("webm", "V_AV1", Some(&av1c), b"av1-pkt"),
    ];

    for &(doc_type, codec_id, priv_data, payload) in cases {
        let mkv = build_minimal_mkv(doc_type, codec_id, priv_data, 320, 180, true, payload);
        let mut demuxer =
            MkvDemuxer::open(Cursor::new(mkv), Path::new("sample.mkv")).expect("open mkv");
        assert_eq!(demuxer.track().width, Some(320));
        assert_eq!(demuxer.track().height, Some(180));
        match (&demuxer.track().codec, codec_id) {
            (VideoCodec::H264 { avcc: c }, "V_MPEG4/ISO/AVC") => assert_eq!(c, &avcc),
            (VideoCodec::Hevc { hvcc: c }, "V_MPEGH/ISO/HEVC") => assert_eq!(c, &hvcc),
            (VideoCodec::Vp9, "V_VP9") => {}
            (VideoCodec::Av1 { config_obus }, "V_AV1") => {
                assert_eq!(config_obus, &[0x0a, 0x0b])
            }
            other => panic!("Unexpected codec mapping for {codec_id}: {other:?}"),
        }
        let pkt = demuxer
            .next_video_packet(1024)
            .expect("read video packet")
            .expect("video packet present");
        assert_eq!(pkt, payload);
        assert!(demuxer.next_video_packet(1024).expect("eof").is_none());
    }
}

#[test]
fn test_mkv_rejects_unsupported_codecs_with_codec_name() {
    for unsupported in ["V_VP8", "V_THEORA"] {
        let mkv = build_minimal_mkv("webm", unsupported, None, 128, 128, false, b"pkt");
        let err = MkvDemuxer::open(Cursor::new(mkv), Path::new("unsupported.webm"))
            .err()
            .expect("unsupported codec should fail");
        let msg = err.to_string();
        assert!(
            msg.contains(unsupported),
            "Expected error mentioning '{unsupported}', got: {msg}"
        );
    }
}

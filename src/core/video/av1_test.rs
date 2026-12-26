use super::*;

// Valid 16x16 AV1 keyframe access unit (TD OBU + SeqHdr OBU + Frame OBU).
const MINIMAL_AV1_16X16_OBU: &[u8] = &[
    0x12, 0x00, 0x0a, 0x06, 0x18, 0x0c, 0xff, 0xdb, 0x00, 0x80, 0x32, 0x10, 0x1c, 0x80, 0x00, 0x00,
    0x58, 0x00, 0x00, 0x00, 0x00, 0xa9, 0x8f, 0x38, 0x78, 0x1b, 0x14, 0x78,
];

#[test]
fn test_av1_decode_minimal_keyframe_and_lifecycle() {
    let mut dec = Av1Decoder::new().expect("rav1d decoder should initialize");

    // Empty packet guard must error cleanly without touching rav1d paths.
    assert!(dec.decode_obu(&[]).is_err());

    // Oversized packet guard must error cleanly before allocation.
    let huge = vec![0u8; MAX_VIDEO_PACKET_BYTES + 1];
    assert!(dec.decode_obu(&huge).is_err());

    let img = match dec
        .decode_obu(MINIMAL_AV1_16X16_OBU)
        .expect("decode minimal AV1 keyframe")
    {
        Some(img) => img,
        None => dec
            .drain()
            .expect("drain AV1 frame")
            .expect("AV1 keyframe must yield an output picture"),
    };
    assert_eq!(img.dimensions(), (16, 16));
}

#[test]
fn test_av1_decode_corrupt_obu_no_panic() {
    let mut dec = Av1Decoder::new().expect("rav1d decoder should initialize");
    let corrupt_samples: [&[u8]; 4] = [
        &[0x12],
        &[0x12, 0x00, 0x0a, 0xff, 0xff, 0xff],
        &[0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0x00, 0x01],
        &MINIMAL_AV1_16X16_OBU[..10],
    ];
    for sample in corrupt_samples {
        let res = dec.decode_obu(sample);
        assert!(matches!(res, Ok(None) | Err(_)));
    }
}

#[test]
fn test_av1_settings_mute_logger_and_cap_frame_size() {
    let settings = build_av1_settings();
    assert_eq!(settings.frame_size_limit, MAX_AV1_FRAME_PIXELS);
    assert!(
        settings.frame_size_limit
            < crate::core::image::MAX_IMAGE_DIMENSION * crate::core::image::MAX_IMAGE_DIMENSION
    );
    assert_eq!(settings.n_threads, 1);
    assert_eq!(settings.max_frame_delay, 1);
    assert_eq!(settings.apply_grain, 0);
}

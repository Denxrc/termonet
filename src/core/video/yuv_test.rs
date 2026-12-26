use super::*;

#[test]
fn test_yuv420_8bit_bt601_and_bt709_conversion() {
    // 3x3 odd dimensions with stride > width to exercise clamping and chroma indexing.
    let y_stride = 4;
    let uv_stride = 3;
    let y = vec![
        235, 235, 235, 0, // row 0 + padding
        16, 16, 16, 0, // row 1 (black) + padding
        126, 126, 126, 0, // row 2 (mid gray) + padding
    ];
    let u = vec![128; uv_stride * 2];
    let v = vec![128; uv_stride * 2];

    for matrix in [ColorMatrix::Bt601, ColorMatrix::Bt709] {
        let spec = YuvFrameSpec {
            width: 3,
            height: 3,
            bit_depth: 8,
            chroma_bit_depth: 8,
            subsampling: ChromaSubsampling::Yuv420,
            full_range: false,
            matrix,
            y: &y,
            u: &u,
            v: &v,
            y_stride,
            u_stride: uv_stride,
            v_stride: uv_stride,
            is_u16_le: false,
        };
        let img = yuv_to_rgb_image(&spec).expect("valid 3x3 YUV420 frame should convert");
        assert_eq!(img.dimensions(), (3, 3));
        let top = img.get_pixel(0, 0);
        assert!(top[0] >= 250 && top[1] >= 250 && top[2] >= 250);
        let mid = img.get_pixel(1, 1);
        assert!(mid[0] <= 5 && mid[1] <= 5 && mid[2] <= 5);
    }
}

#[test]
fn test_yuv_10bit_422_444_and_mono_conversion() {
    // 2x2 10-bit little-endian full-range neutral gray (Y=512, U=512, V=512) -> ~128
    let mut y_le = Vec::new();
    for _ in 0..4 {
        y_le.extend_from_slice(&512u16.to_le_bytes());
    }
    let mut uv_le_422 = Vec::new();
    for _ in 0..2 {
        uv_le_422.extend_from_slice(&512u16.to_le_bytes());
    }
    let img_422 = yuv_to_rgb_image(&YuvFrameSpec {
        width: 2,
        height: 2,
        bit_depth: 10,
        chroma_bit_depth: 10,
        subsampling: ChromaSubsampling::Yuv422,
        full_range: true,
        matrix: ColorMatrix::Bt709,
        y: &y_le,
        u: &uv_le_422,
        v: &uv_le_422,
        y_stride: 4,
        u_stride: 2,
        v_stride: 2,
        is_u16_le: true,
    })
    .expect("10-bit YUV422 should convert");
    assert!((124..=132).contains(&img_422.get_pixel(0, 0)[0]));

    let img_444 = yuv_to_rgb_image(&YuvFrameSpec {
        width: 2,
        height: 2,
        bit_depth: 10,
        chroma_bit_depth: 10,
        subsampling: ChromaSubsampling::Yuv444,
        full_range: true,
        matrix: ColorMatrix::Bt601,
        y: &y_le,
        u: &y_le,
        v: &y_le,
        y_stride: 4,
        u_stride: 4,
        v_stride: 4,
        is_u16_le: true,
    })
    .expect("10-bit YUV444 should convert");
    assert!((124..=132).contains(&img_444.get_pixel(1, 1)[1]));

    let y_mono = [255u8; 4];
    let img_mono = yuv_to_rgb_image(&YuvFrameSpec {
        width: 2,
        height: 2,
        bit_depth: 8,
        chroma_bit_depth: 8,
        subsampling: ChromaSubsampling::Mono,
        full_range: true,
        matrix: ColorMatrix::Bt601,
        y: &y_mono,
        u: &[],
        v: &[],
        y_stride: 2,
        u_stride: 0,
        v_stride: 0,
        is_u16_le: false,
    })
    .expect("8-bit Mono should convert");
    assert_eq!(img_mono.get_pixel(0, 0).0, [255, 255, 255]);
}

#[test]
fn test_yuv_rejects_oversized_or_zero_dimensions() {
    let dummy = [0u8; 64];
    for (w, h) in [(0, 100), (100, 0), (16_385, 16), (16_384, 16_384)] {
        let err = yuv_to_rgb_image(&YuvFrameSpec {
            width: w,
            height: h,
            bit_depth: 8,
            chroma_bit_depth: 8,
            subsampling: ChromaSubsampling::Mono,
            full_range: true,
            matrix: ColorMatrix::Bt601,
            y: &dummy,
            u: &[],
            v: &[],
            y_stride: w as usize,
            u_stride: 0,
            v_stride: 0,
            is_u16_le: false,
        })
        .unwrap_err();
        assert!(
            err.to_string().contains("Video")
                || err.to_string().contains("dimension")
                || err.to_string().contains("alloc"),
            "Unexpected error for {w}x{h}: {err}"
        );
    }
}

#[test]
fn test_yuv_mixed_luma_and_chroma_bit_depth() {
    // 8-bit luma (235) with 10-bit neutral chroma (512) packed as u16 LE -> near-white.
    let mut y8_le = Vec::new();
    let mut uv10_le = Vec::new();
    for _ in 0..4 {
        y8_le.extend_from_slice(&235u16.to_le_bytes());
    }
    uv10_le.extend_from_slice(&512u16.to_le_bytes());

    let img_8_10 = yuv_to_rgb_image(&YuvFrameSpec {
        width: 2,
        height: 2,
        bit_depth: 8,
        chroma_bit_depth: 10,
        subsampling: ChromaSubsampling::Yuv420,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y8_le,
        u: &uv10_le,
        v: &uv10_le,
        y_stride: 4,
        u_stride: 2,
        v_stride: 2,
        is_u16_le: true,
    })
    .expect("mixed 8-bit luma / 10-bit chroma should convert");
    let px = img_8_10.get_pixel(0, 0).0;
    assert!(
        px[0] >= 250 && px[1] >= 250 && px[2] >= 250,
        "Expected near-white pixel, got {px:?}"
    );

    // 10-bit luma (940) with 8-bit neutral chroma (128) packed as u16 LE -> near-white.
    let mut y10_le = Vec::new();
    let mut uv8_le = Vec::new();
    for _ in 0..4 {
        y10_le.extend_from_slice(&940u16.to_le_bytes());
    }
    uv8_le.extend_from_slice(&128u16.to_le_bytes());

    let img_10_8 = yuv_to_rgb_image(&YuvFrameSpec {
        width: 2,
        height: 2,
        bit_depth: 10,
        chroma_bit_depth: 8,
        subsampling: ChromaSubsampling::Yuv420,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y10_le,
        u: &uv8_le,
        v: &uv8_le,
        y_stride: 4,
        u_stride: 2,
        v_stride: 2,
        is_u16_le: true,
    })
    .expect("mixed 10-bit luma / 8-bit chroma should convert");
    let px = img_10_8.get_pixel(0, 0).0;
    assert!(
        px[0] >= 250 && px[1] >= 250 && px[2] >= 250,
        "Expected near-white pixel, got {px:?}"
    );

    // Unsupported chroma bit depth must fail.
    assert!(
        yuv_to_rgb_image(&YuvFrameSpec {
            width: 2,
            height: 2,
            bit_depth: 8,
            chroma_bit_depth: 14,
            subsampling: ChromaSubsampling::Yuv420,
            full_range: false,
            matrix: ColorMatrix::Bt709,
            y: &y8_le,
            u: &uv10_le,
            v: &uv10_le,
            y_stride: 4,
            u_stride: 2,
            v_stride: 2,
            is_u16_le: true,
        })
        .is_err()
    );

    // 10-bit chroma without u16 LE packing must fail.
    assert!(
        yuv_to_rgb_image(&YuvFrameSpec {
            width: 2,
            height: 2,
            bit_depth: 8,
            chroma_bit_depth: 10,
            subsampling: ChromaSubsampling::Yuv420,
            full_range: false,
            matrix: ColorMatrix::Bt709,
            y: &[235; 4],
            u: &[128; 1],
            v: &[128; 1],
            y_stride: 2,
            u_stride: 1,
            v_stride: 1,
            is_u16_le: false,
        })
        .is_err()
    );
}

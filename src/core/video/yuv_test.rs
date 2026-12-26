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

#[test]
fn test_yuv_downsampled_preserves_aspect_and_color() {
    let w = 640u32;
    let h = 360u32;
    let cw = (w / 2) as usize;
    let ch = (h / 2) as usize;
    let y = vec![235u8; (w * h) as usize];
    let u = vec![128u8; cw * ch];
    let v = vec![128u8; cw * ch];
    let spec = YuvFrameSpec {
        width: w,
        height: h,
        bit_depth: 8,
        chroma_bit_depth: 8,
        subsampling: ChromaSubsampling::Yuv420,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y,
        u: &u,
        v: &v,
        y_stride: w as usize,
        u_stride: cw,
        v_stride: cw,
        is_u16_le: false,
    };

    let thumb = yuv_to_rgb_downsampled(&spec, 256).expect("downsampled YUV420 should convert");
    assert_eq!(thumb.dimensions(), (256, 144));
    let px = thumb.get_pixel(128, 72).0;
    assert!(px[0] >= 250 && px[1] >= 250 && px[2] >= 250);
}

#[test]
fn test_yuv_u16_zero_copy_matches_byte_conversion() {
    let y_u16 = [
        235u16, 16, 126, 200, 180, 90, 50, 220, 100, 150, 170, 60, 240, 30, 80, 110,
    ];
    let u_u16 = [128u16, 140, 110, 130];
    let v_u16 = [128u16, 120, 150, 135];
    let y_bytes: Vec<u8> = y_u16.iter().flat_map(|v| v.to_le_bytes()).collect();
    let u_bytes: Vec<u8> = u_u16.iter().flat_map(|v| v.to_le_bytes()).collect();
    let v_bytes: Vec<u8> = v_u16.iter().flat_map(|v| v.to_le_bytes()).collect();

    let byte_img = yuv_to_rgb_image(&YuvFrameSpec {
        width: 4,
        height: 4,
        bit_depth: 8,
        chroma_bit_depth: 8,
        subsampling: ChromaSubsampling::Yuv420,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y_bytes,
        u: &u_bytes,
        v: &v_bytes,
        y_stride: 8,
        u_stride: 4,
        v_stride: 4,
        is_u16_le: true,
    })
    .unwrap();

    let u16_img = yuv_u16_to_rgb_image(&YuvU16FrameSpec {
        width: 4,
        height: 4,
        bit_depth: 8,
        chroma_bit_depth: 8,
        subsampling: ChromaSubsampling::Yuv420,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y_u16,
        y_width: 4,
        y_height: 4,
        y_stride: 4,
        y_crop_x: 0,
        y_crop_y: 0,
        u: &u_u16,
        u_width: 2,
        u_height: 2,
        u_stride: 2,
        u_crop_x: 0,
        u_crop_y: 0,
        v: &v_u16,
        v_width: 2,
        v_height: 2,
        v_stride: 2,
        v_crop_x: 0,
        v_crop_y: 0,
    })
    .unwrap();

    assert_eq!(u16_img.as_raw(), byte_img.as_raw());
}

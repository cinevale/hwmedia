use crate::Codec;
use objc2_core_foundation::CFString;
use objc2_core_media::CMVideoCodecType;
use objc2_video_toolbox::*;

pub struct ProfileLadder {
    pub profile: u32,
    pub levels: Vec<(u32, &'static CFString)>,
}

pub fn profile_ladders(codec: &Codec) -> Vec<ProfileLadder> {
    unsafe {
        match codec {
            Codec::H264 => vec![
                ProfileLadder {
                    profile: 66,
                    levels: vec![
                        (13, kVTProfileLevel_H264_Baseline_1_3),
                        (30, kVTProfileLevel_H264_Baseline_3_0),
                        (31, kVTProfileLevel_H264_Baseline_3_1),
                        (32, kVTProfileLevel_H264_Baseline_3_2),
                        (40, kVTProfileLevel_H264_Baseline_4_0),
                        (41, kVTProfileLevel_H264_Baseline_4_1),
                        (42, kVTProfileLevel_H264_Baseline_4_2),
                        (50, kVTProfileLevel_H264_Baseline_5_0),
                        (51, kVTProfileLevel_H264_Baseline_5_1),
                        (52, kVTProfileLevel_H264_Baseline_5_2),
                    ],
                },
                ProfileLadder {
                    profile: 77,
                    levels: vec![
                        (30, kVTProfileLevel_H264_Main_3_0),
                        (31, kVTProfileLevel_H264_Main_3_1),
                        (32, kVTProfileLevel_H264_Main_3_2),
                        (40, kVTProfileLevel_H264_Main_4_0),
                        (41, kVTProfileLevel_H264_Main_4_1),
                        (42, kVTProfileLevel_H264_Main_4_2),
                        (50, kVTProfileLevel_H264_Main_5_0),
                        (51, kVTProfileLevel_H264_Main_5_1),
                        (52, kVTProfileLevel_H264_Main_5_2),
                    ],
                },
                ProfileLadder {
                    profile: 100,
                    levels: vec![
                        (30, kVTProfileLevel_H264_High_3_0),
                        (31, kVTProfileLevel_H264_High_3_1),
                        (32, kVTProfileLevel_H264_High_3_2),
                        (40, kVTProfileLevel_H264_High_4_0),
                        (41, kVTProfileLevel_H264_High_4_1),
                        (42, kVTProfileLevel_H264_High_4_2),
                        (50, kVTProfileLevel_H264_High_5_0),
                        (51, kVTProfileLevel_H264_High_5_1),
                        (52, kVTProfileLevel_H264_High_5_2),
                    ],
                },
            ],
            Codec::Hevc => vec![
                ProfileLadder {
                    profile: 1,
                    levels: vec![(u32::MAX, kVTProfileLevel_HEVC_Main_AutoLevel)],
                },
                ProfileLadder {
                    profile: 2,
                    levels: vec![(u32::MAX, kVTProfileLevel_HEVC_Main10_AutoLevel)],
                },
            ],
            _ => Vec::new(),
        }
    }
}

pub struct DecoderTrials {
    pub max_width: u32,
    pub max_height: u32,
    pub bit_depths: Vec<u8>,
    pub profiles: Vec<crate::ProfileCaps>,
    pub chroma_formats: Vec<crate::ChromaFormat>,
}

pub fn decoder_trials(codec: &Codec) -> DecoderTrials {
    let Some(_codec_type) = crate::apple::probe::video_codec_type(codec) else {
        return DecoderTrials::none();
    };
    let mut out = DecoderTrials::none();
    for (w, h) in crate::apple::probe::SIZE_LADDER {
        if crate::apple::decoder::probe_decode_size(codec, w, h) {
            out.max_width = w;
            out.max_height = h;
            break;
        }
    }
    out.bit_depths = match codec {
        Codec::Hevc | Codec::Av1 | Codec::ProRes => vec![8, 10],
        _ => vec![8],
    };
    out.chroma_formats = vec![crate::ChromaFormat::Yuv420];
    out.profiles = decoder_profiles(codec);
    out
}

impl DecoderTrials {
    fn none() -> Self {
        Self {
            max_width: 0,
            max_height: 0,
            bit_depths: Vec::new(),
            profiles: Vec::new(),
            chroma_formats: Vec::new(),
        }
    }
}

pub fn profile_level_name(
    codec: &Codec,
    profile: Option<u32>,
    level: Option<u32>,
    bit_depth: u8,
) -> Option<&'static CFString> {
    let profile = match (profile, codec, bit_depth) {
        (Some(p), _, _) => p,
        (None, Codec::Hevc, d) if d > 8 => 2,
        _ => return None,
    };
    let ladders = profile_ladders(codec);
    let ladder = ladders.iter().find(|l| l.profile == profile)?;
    match level {
        Some(level) => ladder
            .levels
            .iter()
            .find(|(l, _)| *l == level)
            .map(|(_, n)| *n),
        None => ladder.levels.last().map(|(_, n)| *n),
    }
}

pub fn decoder_profiles(codec: &Codec) -> Vec<crate::ProfileCaps> {
    let mut found = Vec::new();
    for ladder in profile_ladders(codec) {
        let depth = if codec == &Codec::Hevc && ladder.profile == 2 {
            10
        } else {
            8
        };
        for (level, _) in ladder.levels.iter().rev() {
            let level_arg = (*level != u32::MAX).then_some(*level);
            let opened = crate::apple::decoder::trial_description(
                codec,
                640,
                360,
                Some(ladder.profile),
                level_arg,
                depth,
            )
            .and_then(|d| crate::apple::decoder::open_trial_session(&d))
            .is_some();
            if opened {
                found.push(crate::ProfileCaps {
                    profile: ladder.profile,
                    max_level: *level,
                });
                break;
            }
        }
    }
    found
}

pub fn encoder_bit_depths(codec: &Codec, _codec_type: CMVideoCodecType) -> Vec<u8> {
    match codec {
        Codec::Hevc => vec![8, 10],
        _ => vec![8],
    }
}

/// An av1C record (AV1-ISOBMFF section 2.3) holding a minimal sequence header for 4:2:0 `width` x `height` video at
/// `bit_depth` (8 or 10, main profile), at the lowest level whose picture size fits: VideoToolbox refuses to open an
/// AV1 session without one, so the size probe needs it.
pub fn trial_av1c(width: u32, height: u32, bit_depth: u8) -> Vec<u8> {
    // MaxPicSize per seq_level_idx (AV1 Annex A.3), levels 2.0 to 6.0; larger takes 31, "maximum parameters".
    const LEVELS: [(u32, u64); 7] = [
        (0, 147_456),
        (1, 278_784),
        (4, 665_856),
        (5, 1_065_024),
        (8, 2_359_296),
        (12, 8_912_896),
        (16, 35_651_584),
    ];
    let area = u64::from(width) * u64::from(height);
    let level = LEVELS
        .iter()
        .find(|(_, max)| area <= *max)
        .map_or(31, |(idx, _)| *idx);
    let high_bitdepth = bit_depth > 8;
    let (w, h) = (width.max(1) - 1, height.max(1) - 1);
    let width_bits = (32 - w.leading_zeros()).max(1);
    let height_bits = (32 - h.leading_zeros()).max(1);

    let mut bits = Bits::default();
    bits.put(0, 3); // seq_profile: main
    bits.put(0, 2); // still_picture, reduced_still_picture_header
    bits.put(0, 2); // timing_info_present_flag, initial_display_delay_present_flag
    bits.put(0, 5); // operating_points_cnt_minus_1
    bits.put(0, 12); // operating_point_idc[0]
    bits.put(level, 5); // seq_level_idx[0]
    if level > 7 {
        bits.put(0, 1); // seq_tier[0]: main
    }
    bits.put(width_bits - 1, 4);
    bits.put(height_bits - 1, 4);
    bits.put(w, width_bits);
    bits.put(h, height_bits);
    bits.put(0, 1); // frame_id_numbers_present_flag

    // 128x128 superblocks, filter intra, intra edge, interintra, masked compound, warped motion, dual filter,
    // order hint, jnt_comp, ref frame mvs, choose screen content tools, choose integer mv: all on.
    bits.put(0xfff, 12);
    bits.put(6, 3); // order_hint_bits_minus_1
    bits.put(0b011, 3); // enable_superres off, enable_cdef and enable_restoration on
    bits.put(u32::from(high_bitdepth), 1);
    bits.put(0, 3); // mono_chrome, color_description_present_flag, color_range
    bits.put(0, 2); // chroma_sample_position (4:2:0 is implied by the main profile)
    bits.put(0, 2); // separate_uv_delta_q, film_grain_params_present
    let payload = bits.trailing();

    // OBU header: a sequence header (type 1) with a size field; then av1C's four bytes and the OBU.
    let mut record = vec![
        0x81,
        level as u8,
        (u8::from(high_bitdepth) << 6) | 0b1100,
        0,
        0x0a,
    ];
    let mut len = payload.len();
    loop {
        let byte = (len & 0x7f) as u8;
        len >>= 7;
        record.push(if len == 0 { byte } else { byte | 0x80 });
        if len == 0 {
            break;
        }
    }
    record.extend(payload);
    record
}

/// Big-endian bits into bytes, for [`trial_av1c`].
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: u32,
}

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        for i in (0..count).rev() {
            if self.used % 8 == 0 {
                self.bytes.push(0);
            }
            if (value >> i) & 1 == 1 {
                if let Some(last) = self.bytes.last_mut() {
                    *last |= 0x80 >> (self.used % 8);
                }
            }
            self.used += 1;
        }
    }

    /// AV1's trailing bits: a one, then zeros to the byte.
    fn trailing(mut self) -> Vec<u8> {
        self.put(1, 1);
        while self.used % 8 != 0 {
            self.put(0, 1);
        }
        self.bytes
    }
}

#[cfg(test)]
mod trial_tests {
    use super::*;
    use crate::parse::av1::{parse_sequence_header, split_obus};

    /// Regression: AV1 never showed as a hardware decoder on Apple M3 and later, where VideoToolbox decodes it: the
    /// size probe opened trial sessions with no av1C, which VideoToolbox refuses, so every size failed.
    #[test]
    fn a_trial_av1c_holds_a_sequence_header_for_the_size_and_depth() {
        for (w, h, depth) in [
            (3840, 2160, 8),
            (1920, 1080, 10),
            (16384, 8640, 8),
            (256, 144, 8),
        ] {
            let record = trial_av1c(w, h, depth);
            assert_eq!(record.first(), Some(&0x81), "marker and version");
            let obus = split_obus(record.get(4..).unwrap_or_default()).expect("configOBUs parse");
            assert_eq!(obus.len(), 1);
            assert_eq!(obus[0].kind, 1, "a sequence header OBU");
            let header =
                parse_sequence_header(obus[0].payload).expect("the sequence header parses");
            assert_eq!(header.max_size(), (w, h));
            assert_eq!(header.bit_depth, depth);
            assert_eq!((header.subsampling_x, header.subsampling_y), (1, 1));
            assert_eq!(header.profile, 0);
            assert_eq!(
                record[2] & 0x40 != 0,
                depth > 8,
                "the record's high_bitdepth"
            );
        }
    }
}

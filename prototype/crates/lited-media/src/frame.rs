//! 采集帧表示。

/// 一帧采集结果（RGB8，按行紧凑排列）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub captured_at_ms: u64,
}

impl Frame {
    pub fn new(width: u32, height: u32, rgb: Vec<u8>, captured_at_ms: u64) -> Self {
        debug_assert_eq!(rgb.len(), (width * height * 3) as usize);
        Self { width, height, rgb, captured_at_ms }
    }

    pub fn byte_len(&self) -> usize {
        self.rgb.len()
    }

    /// 采样指纹：只取 1/64 的像素，用于"静止桌面"判定，开销可忽略。
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let step = 192; // 约每 64 个像素取一个采样点
        let mut i = 0;
        while i < self.rgb.len() {
            hash ^= self.rgb[i] as u64;
            hash = hash.wrapping_mul(0x100_0000_01b3);
            i += step;
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_frames_share_fingerprint() {
        let a = Frame::new(4, 4, vec![7u8; 48], 0);
        let b = Frame::new(4, 4, vec![7u8; 48], 100);
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn changed_frame_has_different_fingerprint() {
        let a = Frame::new(40, 40, vec![0u8; 40 * 40 * 3], 0);
        let mut data = vec![0u8; 40 * 40 * 3];
        data[0] = 255;
        let b = Frame::new(40, 40, data, 0);
        assert_ne!(a.fingerprint(), b.fingerprint());
    }
}

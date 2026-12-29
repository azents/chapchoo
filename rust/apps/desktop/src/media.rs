// Only return recognized media to the preview renderer. The player checks codec support.
pub(crate) fn is_video(bytes: &[u8]) -> bool {
    infer::is_video(&bytes[..bytes.len().min(4096)])
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_video_containers_without_trusting_extensions() {
        let mut webm = b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm".to_vec();
        webm.resize(512, 0);
        assert!(super::is_video(&webm));
        assert!(super::is_video(b"\0\0\0\x18ftypisom\0\0\0\0isommp42"));
        assert!(super::is_video(b"\0\0\0\x14ftypqt  \0\0\0\0qt  "));
        assert!(!super::is_video(b"<html>video.webm</html>"));
    }
}

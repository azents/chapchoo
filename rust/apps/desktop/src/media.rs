// Restrict the original IPC response to media. The player validates the stream.
pub(crate) fn is_webm(bytes: &[u8]) -> bool {
    const DOC_TYPE: &[u8] = b"\x42\x82\x84webm";
    bytes.starts_with(b"\x1a\x45\xdf\xa3")
        && bytes[..bytes.len().min(4096)]
            .windows(DOC_TYPE.len())
            .any(|element| element == DOC_TYPE)
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_webm_but_not_other_ebml_files() {
        assert!(super::is_webm(b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm"));
        assert!(!super::is_webm(b"\x1a\x45\xdf\xa3\x42\x82\x88matroska"));
        assert!(!super::is_webm(b"\x42\x82\x84webm"));
    }
}

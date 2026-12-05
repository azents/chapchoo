//! Predictable byte budget for attachment-bearing native input.

pub const MAX_NATIVE_INPUT_FRAME_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_STAGED_ATTACHMENT_PATH_BYTES: usize = 4096;
pub const ATTACHMENT_CONTEXT_OPEN: &str = "\n\n<chapchoo-attachments>\n[";
pub const ATTACHMENT_CONTEXT_CLOSE: &str = "]\n</chapchoo-attachments>";

// Covers the outer quotes, request envelope, and bounded native identifiers
// and options. The native writer still checks the exact frame.
const NATIVE_ENVELOPE_RESERVE: usize = 8192;
// Escaping one byte as \uNNNN inside the metadata string and escaping that
// string again for the outer JSON request can take seven bytes.
const MAX_NESTED_ESCAPED_BYTES: usize = 7;

#[derive(Debug, thiserror::Error)]
#[error("Attachment input exceeds the native frame budget")]
pub struct AttachmentInputBudgetExceeded;

/// Charge the unchanged body, ordered context, and enclosing native request
/// before admission. Generated paths are not known yet, so charge their bound.
pub fn check_attachment_input_budget<'a>(
    body: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), AttachmentInputBudgetExceeded> {
    let mut context = NATIVE_ENVELOPE_RESERVE
        + encoded_len(ATTACHMENT_CONTEXT_OPEN)
        + encoded_len(ATTACHMENT_CONTEXT_CLOSE);
    for name in names {
        let span = name
            .len()
            .checked_add(MAX_STAGED_ATTACHMENT_PATH_BYTES)
            .and_then(|bytes| bytes.checked_mul(MAX_NESTED_ESCAPED_BYTES))
            .ok_or(AttachmentInputBudgetExceeded)?;
        context = context
            .checked_add(span)
            .and_then(|bytes| bytes.checked_add(encoded_len(r#"{"display_name":"","path":""},"#)))
            .filter(|bytes| *bytes <= MAX_NATIVE_INPUT_FRAME_BYTES)
            .ok_or(AttachmentInputBudgetExceeded)?;
    }
    if body.len() > MAX_NATIVE_INPUT_FRAME_BYTES - context
        || encoded_len(body) > MAX_NATIVE_INPUT_FRAME_BYTES - context
    {
        return Err(AttachmentInputBudgetExceeded);
    }
    Ok(())
}

fn encoded_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\x08' | b'\x09' | b'\x0a' | b'\x0c' | b'\x0d' => 2,
            0..=31 => 6,
            _ => 1,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_measurement_includes_json_escapes_and_utf8() -> Result<(), serde_json::Error> {
        let custom = "\"\\\n\r\t\u{8}\u{c}\u{1}한글\u{2028}";
        assert_eq!(
            encoded_len(custom) + 2,
            serde_json::to_string(custom)?.len()
        );
        let body = "\"".repeat(MAX_NATIVE_INPUT_FRAME_BYTES / 2);
        assert!(check_attachment_input_budget(&body, ["one"]).is_err());
        assert!(check_attachment_input_budget("  보존할 본문  ", ["<tag>", "\"quote\""]).is_ok());
        Ok(())
    }
}

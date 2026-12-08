//! Read the current kernel boot identity without changing the system.
use std::process::Command;

pub(super) fn boot_identity() -> Option<String> {
    Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.bootsessionuuid"])
        .output()
        .ok()
        .filter(|result| result.status.success())
        .and_then(|result| String::from_utf8(result.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| valid_boot(value.as_bytes()))
}

fn valid_boot(bytes: &[u8]) -> bool {
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(position, byte)| {
            if [8, 13, 18, 23].contains(&position) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

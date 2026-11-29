//! The link to the "Runtime or adapter request" issue form, filled in.
//!
//! GitHub fills an issue form's fields from query parameters named after the
//! fields' ids. The ids here must match `.github/ISSUE_TEMPLATE/runtime-request.yml`
//! (a test in `tests/setup.rs` reads that file and checks them).

pub const FORM_URL: &str = "https://github.com/ifBars/palmhook/issues/new";
pub const TEMPLATE: &str = "runtime-request.yml";

/// Field ids of the issue form that the installer fills in.
pub const FIELD_IDS: [&str; 5] = ["runtime", "repo", "version", "sha256", "exe"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub runtime: String,
    pub repo: String,
    pub version: String,
    pub sha256: String,
    pub exe: String,
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

impl Request {
    pub fn url(&self) -> String {
        let mut url = format!("{FORM_URL}?template={TEMPLATE}");
        let title = match (self.runtime.is_empty(), self.version.is_empty()) {
            (true, _) => String::new(),
            (false, true) => format!("[runtime] {}", self.runtime),
            (false, false) => format!("[runtime] {} {}", self.runtime, self.version),
        };
        let fields = [
            ("title", title.as_str()),
            ("runtime", self.runtime.as_str()),
            ("repo", self.repo.as_str()),
            ("version", self.version.as_str()),
            ("sha256", self.sha256.as_str()),
            ("exe", self.exe.as_str()),
        ];
        for (id, value) in fields {
            if !value.is_empty() {
                url.push_str(&format!("&{id}={}", encode(value)));
            }
        }
        url
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_form() {
        let request = Request {
            runtime: "ScarlettPort".into(),
            repo: "https://github.com/ZigZagBoi1/ScarlettPort".into(),
            version: "0.5.8 beta".into(),
            sha256: "ab".repeat(32),
            exe: "scarlett.exe".into(),
        };
        let url = request.url();
        assert!(url.starts_with(
            "https://github.com/ifBars/palmhook/issues/new?template=runtime-request.yml&"
        ));
        assert!(url.contains("&title=%5Bruntime%5D%20ScarlettPort%200.5.8%20beta"));
        assert!(url.contains("&repo=https%3A%2F%2Fgithub.com%2FZigZagBoi1%2FScarlettPort"));
        assert!(url.contains(&format!("&sha256={}", "ab".repeat(32))));
        assert!(url.ends_with("&exe=scarlett.exe"));
        assert!(!url.contains(' '));
    }

    #[test]
    fn empty_request_is_the_bare_form() {
        assert_eq!(
            Request::default().url(),
            "https://github.com/ifBars/palmhook/issues/new?template=runtime-request.yml"
        );
    }
}

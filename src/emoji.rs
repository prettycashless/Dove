use regex::Regex;
use std::sync::OnceLock;

/// One custom emoji from the current Discord server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEmoji {
    pub name: String,
    pub id: String,
    pub animated: bool,
}

impl ServerEmoji {
    /// The real Discord tag, e.g. `<:wave:123>` or `<a:dance:456>`.
    pub fn tag(&self) -> String {
        if self.animated {
            format!("<a:{}:{}>", self.name, self.id)
        } else {
            format!("<:{}:{}>", self.name, self.id)
        }
    }
}

/// Turns raw Discord emoji tags (`<:name:id>`, `<a:name:id>`) into readable
/// `:name:` tokens, so the model sees emoji the way people write them.
pub fn humanize_tags(text: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let re = TAG_RE.get_or_init(|| Regex::new(r"<a?:([A-Za-z0-9_~]+):\d{5,}>").unwrap());
    re.replace_all(text, ":$1:").to_string()
}

/// Expands `:name:` tokens the model wrote back into real Discord emoji tags,
/// using the server's emoji catalog. Unknown names are left as plain text.
pub fn expand_names(text: &str, emojis: &[ServerEmoji]) -> String {
    if emojis.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find(':') {
            Some(end) => {
                let name = &after[..end];
                match emojis.iter().find(|e| e.name == name) {
                    Some(emoji) => {
                        out.push_str(&emoji.tag());
                        rest = &after[end + 1..];
                    }
                    None => {
                        out.push(':');
                        rest = after;
                    }
                }
            }
            None => {
                out.push(':');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

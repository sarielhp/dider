use std::fmt::Write as _;

pub fn url_encode(s: &str) -> String {
    let mut encoded = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            encoded.push(b as char);
        } else {
            let _ = write!(encoded, "%{:02X}", b);
        }
    }
    encoded
}

pub fn strip_html_tags(s: &str) -> String {
    let unescaped = s
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'");
    let mut result = String::with_capacity(unescaped.len());
    let mut in_tag = false;
    for c in unescaped.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            result.push(c);
        }
    }
    let replaced = result.replace("&amp;", "\\&");
    clean_latex_ampersands(&replaced).trim().to_string()
}

pub fn clean_latex_ampersands(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '&' && (i == 0 || chars[i - 1] != '\\') {
            out.push_str("\\&");
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[path = "text_helpers_tests.rs"]
mod tests;

//! Shared product identity for every generated HTML page.

pub const PRODUCT_NAME: &str = "dbcanon";
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const MARK: &str =
    "<svg class=\"brand-svg\" viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\">\
<ellipse cx=\"12\" cy=\"5.6\" rx=\"7\" ry=\"2.9\"/>\
<path d=\"M5 5.6v6.1c0 1.6 3.1 2.9 7 2.9s7-1.3 7-2.9V5.6\"/>\
<path d=\"M5 11.7v6.1c0 1.6 3.1 2.9 7 2.9 1.2 0 2.4-.1 3.4-.4\"/>\
<path d=\"M14.8 20.1l2.1 2.1 4.1-4.4\"/>\
</svg>";

pub const BRAND_STYLE: &str = ".brandbar{display:flex;align-items:center;gap:8px;padding:6px 20px;background:#0b1728;color:#dbe6f3;font-size:12px}\
.brand-logo{display:inline-flex;width:16px;height:16px}\
.brand-svg{width:16px;height:16px;fill:none;stroke:#7fb0ff;stroke-width:1.6;stroke-linecap:round;stroke-linejoin:round}\
.brand-name{font-weight:700;letter-spacing:.02em}\
.brand-version{color:#8fa8c4;font-family:SFMono-Regular,Consolas,\"Liberation Mono\",monospace}\
.brand-hint{margin-left:auto;color:#8fa8c4}";

pub fn brand_bar(hint: &str) -> String {
    format!(
        "<div class=\"brandbar\"><span class=\"brand-logo\">{mark}</span>\
<span class=\"brand-name\">{name}</span><span class=\"brand-version\">v{version}</span>\
<span class=\"brand-hint\">{hint}</span></div>",
        mark = MARK,
        name = PRODUCT_NAME,
        version = PRODUCT_VERSION,
        hint = hint
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_carries_name_version_and_mark() {
        let bar = brand_bar("本地离线报告");
        assert!(bar.contains("brandbar"));
        assert!(bar.contains(">dbcanon<"));
        assert!(bar.contains(PRODUCT_VERSION));
        assert!(bar.contains("<svg"));
        assert!(bar.contains("本地离线报告"));
    }
}

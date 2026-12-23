//! Shared product identity for every generated HTML page.

pub const PRODUCT_NAME: &str = "dbcanon";
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const MARK: &str =
    "<svg class=\"brand-svg\" viewBox=\"0 0 32 32\" width=\"20\" height=\"20\" aria-hidden=\"true\" focusable=\"false\"><rect width=\"32\" height=\"32\" rx=\"7\" fill=\"#0b0c0e\"/><path fill=\"#ffffff\" d=\"M9.5 8h14.5v3.2h-3.6l-2 2H7.5v-3.2z\"/><path fill=\"#ffffff\" d=\"M7.5 14.2h9l2 1.8-2 1.8h-9z\"/><path fill=\"#ffffff\" d=\"M7.5 20.8h10.9l2 2h3.6V26H9.5l-2-2z\"/><path fill=\"#10b981\" d=\"M21.4 12.2H24v7.6h-2.6l-2-1.8v-4z\"/></svg>";

pub const BRAND_STYLE: &str = ".brandbar{display:flex;align-items:center;gap:8px;padding:7px 20px;background:var(--glass,rgba(255,255,255,.82));border-bottom:1px solid var(--line-sub,rgba(15,23,42,.08));color:var(--muted,#4e5563);font-size:12px}.brand-logo{display:inline-flex;align-items:center;justify-content:center;width:20px;height:20px;flex:none}.brand-svg{display:block;width:20px;height:20px;border-radius:5px}.brand-name{font-weight:700;color:var(--ink,#0f1115);letter-spacing:-.01em}.brand-version{color:var(--muted,#4e5563);font-family:SFMono-Regular,Consolas,\"Liberation Mono\",monospace;font-size:11px}.brand-hint{margin-left:auto;color:var(--muted,#4e5563)}";

pub fn brand_bar(hint: &str) -> String {
    format!(
        "<div class=\"brandbar\"><span class=\"brand-logo\">{mark}</span><span class=\"brand-name\">{name}</span><span class=\"brand-version\">v{version}</span><span class=\"brand-hint\">{hint}</span></div>",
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
        assert!(bar.contains("#10b981"));
        assert!(bar.contains("本地离线报告"));
    }
}

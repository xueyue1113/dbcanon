pub const STYLE: &str = r##"
:root{color-scheme:light;--ink:#1c2430;--muted:#5b6675;--line:#dfe4ea;--bg:#f4f6f8;--card:#fff;--accent:#1f5fbf;--soft:#eaf1fb;--warn:#a8600a;--warn-bg:#fff6e6;--bad:#b3261e;--bad-bg:#fdeeec;--ok:#1b6e3f;--ok-bg:#e9f6ee;--mono:"SFMono-Regular",Consolas,"Liberation Mono",Menlo,monospace}
*{box-sizing:border-box}
html,body{margin:0;height:100%}
body{background:var(--bg);color:var(--ink);font:14px/1.55 -apple-system,BlinkMacSystemFont,"Segoe UI","Microsoft YaHei","PingFang SC",sans-serif}
#app{display:flex;flex-direction:column;height:100vh}
.brandbar{display:flex;align-items:center;gap:8px;padding:5px 20px;background:#0b1728;color:#dbe6f3;font-size:12px;flex:none}
.brand-logo{display:inline-flex;width:16px;height:16px}
.brand-svg{width:16px;height:16px;fill:none;stroke:#7fb0ff;stroke-width:1.6;stroke-linecap:round;stroke-linejoin:round}
.brand-name{font-weight:700;letter-spacing:.02em}
.brand-version{color:#8fa8c4;font-family:var(--mono)}
.brand-hint{margin-left:auto;color:#8fa8c4}
.top{display:flex;align-items:center;gap:16px;flex-wrap:wrap;padding:12px 20px;background:#13233a;color:#fff}
.brand{display:flex;flex-direction:column;min-width:220px}
.brand h1{margin:0;font-size:17px;font-weight:600}
.brand p{margin:0;font-size:12px;color:#b9c8db}
.search{flex:1 1 260px;min-width:200px;max-width:520px;padding:8px 12px;border:1px solid #3a4d68;border-radius:6px;background:#0d1a2c;color:#fff;font-size:14px;outline:none}
.search:focus{border-color:#7fb0ff}
.toggle{margin-left:auto;padding:6px 12px;border:1px solid #3a4d68;border-radius:6px;background:transparent;color:#fff;font-size:13px;cursor:pointer}
.toggle:hover{background:#1d3352}
.stats{padding:6px 20px;background:#fff;border-bottom:1px solid var(--line);color:var(--muted);font-size:12px}
.kpis{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:1px;background:var(--line);border-bottom:1px solid var(--line)}
.kpi{display:flex;flex-direction:column;gap:2px;align-items:flex-start;padding:10px 14px;border:0;background:#fff;color:inherit;font:inherit;text-align:left;cursor:default}
.kpi:disabled{opacity:1}
.kpi[data-f]{cursor:pointer}
.kpi[data-f]:hover{background:var(--soft)}
.kpi.on{background:var(--soft);box-shadow:inset 0 -2px 0 var(--accent)}
.kpi-v{font-size:20px;font-weight:600;line-height:1.15;font-variant-numeric:tabular-nums}
.kpi-k{font-size:11.5px;color:var(--muted)}
.kpi-sub{font-size:11px;color:var(--muted)}
.kpi.warn .kpi-v{color:var(--warn)}
.kpi.bad .kpi-v{color:var(--bad)}
.layout{display:flex;flex:1;min-height:0}
.side{width:270px;flex:none;border-right:1px solid var(--line);background:#fff;display:flex;flex-direction:column;min-height:0}
.side-head{padding:8px 12px;font-size:12px;color:var(--muted);border-bottom:1px solid var(--line)}
.side-list{overflow:auto;flex:1}
.filters{display:flex;gap:6px;flex-wrap:wrap;padding:8px 12px;border-bottom:1px solid var(--line);background:#fff}
.filter{padding:3px 9px;border:1px solid var(--line);border-radius:12px;background:#fff;font-size:12px;cursor:pointer;color:var(--muted);font-family:inherit}
.filter:hover{border-color:#9fc2ee;color:#1e4e8c}
.filter.on{background:var(--soft);border-color:#9fc2ee;color:#1e4e8c;font-weight:600}
.gapdl{margin-left:auto;padding:3px 9px;border:1px solid var(--accent);border-radius:12px;background:#fff;color:var(--accent);font-size:12px;cursor:pointer;font-family:inherit}
.gapdl:hover{background:var(--soft)}
.toast{position:fixed;left:50%;bottom:26px;transform:translateX(-50%) translateY(14px);padding:7px 16px;border-radius:16px;background:#13233a;color:#fff;font-size:12.5px;opacity:0;pointer-events:none;transition:opacity .18s,transform .18s;z-index:9}
.toast.on{opacity:1;transform:translateX(-50%) translateY(0)}
.side-item{display:block;width:100%;text-align:left;padding:7px 12px;border:0;border-bottom:1px solid #f0f2f5;background:#fff;cursor:pointer;font:inherit;color:inherit}
.side-item:hover{background:var(--soft)}
.side-item.on{background:var(--soft);box-shadow:inset 3px 0 0 var(--accent)}
.side-name{display:block;font-family:var(--mono);font-size:12.5px;word-break:break-all}
.side-item.on .side-name{font-weight:600}
.side-meta{display:block;font-size:11.5px;color:var(--muted)}
.side-item.has-issue .side-meta{color:var(--warn)}
.side-more,.empty{padding:12px;color:var(--muted);font-size:12.5px}
.main{flex:1;overflow:auto;padding:18px 22px 60px;min-width:0}
.thead{display:flex;align-items:flex-start;gap:12px;flex-wrap:wrap}
.tname{margin:0;font-family:var(--mono);font-size:22px;font-weight:600;word-break:break-all}
.badges{display:flex;gap:6px;flex-wrap:wrap;align-items:center;padding-top:4px}
.badge{display:inline-block;padding:1px 8px;border-radius:10px;border:1px solid var(--line);font-size:12px;white-space:nowrap;background:#fff;color:var(--muted)}
.badge.view{color:#1e4e8c;border-color:#9fc2ee;background:#eef4fd}
.badge.tmp{color:var(--warn);border-color:#e0c08b;background:var(--warn-bg)}
.badge.warn{color:var(--warn);border-color:#e0c08b;background:var(--warn-bg)}
.badge.bad{color:var(--bad);border-color:#e6a7a2;background:var(--bad-bg)}
.badge.ok{color:var(--ok);border-color:#9bd4b3;background:var(--ok-bg)}
.badge.info{color:#1e4e8c;border-color:#9fc2ee;background:#eef4fd}
.copy{margin-left:auto;padding:6px 14px;border:1px solid var(--accent);border-radius:6px;background:var(--accent);color:#fff;font-size:13px;cursor:pointer}
.copy:hover{background:#184f9f}
.copy.done{background:var(--ok);border-color:var(--ok)}
.comment{margin:8px 0 0;color:var(--ink)}
.meta{margin:4px 0 0;color:var(--muted);font-size:12.5px}
.panel{margin-top:18px;background:var(--card);border:1px solid var(--line);border-radius:8px;overflow:hidden}
.panel h2{margin:0;padding:10px 14px;font-size:14px;border-bottom:1px solid var(--line);background:#fafbfc;display:flex;gap:10px;align-items:baseline;flex-wrap:wrap}
.panel h2 small{font-weight:400;color:var(--muted);font-size:12px}
.panel .body{padding:12px 14px}
.scroll{max-height:460px;overflow:auto}
table.cols{width:100%;border-collapse:collapse}
.cols th{position:sticky;top:0;background:#fafbfc;color:var(--muted);font-weight:600;font-size:12px;text-align:left;padding:7px 10px;border-bottom:1px solid var(--line);white-space:nowrap;z-index:1}
.cols td{padding:6px 10px;border-bottom:1px solid #f0f2f5;vertical-align:top}
.cols tr:hover td{background:#f8fafc}
.cols tr.hit td{background:#fffbe6}
.mono{font-family:var(--mono);font-size:12.5px;word-break:break-all}
.muted{color:var(--muted)}
.miss{color:var(--bad);font-size:12px}
.src{font-size:11.5px;color:var(--muted);white-space:nowrap}
.pbar{display:inline-block;width:70px;height:7px;border-radius:4px;background:#e8ecf1;vertical-align:middle;overflow:hidden}
.pbar i{display:block;height:100%;background:var(--accent)}
.chips{display:flex;flex-wrap:wrap;gap:4px;margin-top:3px}
.chip{padding:0 6px;border:1px solid var(--line);border-radius:4px;background:#fafbfc;font-family:var(--mono);font-size:11.5px;word-break:break-all}
.legend{display:flex;gap:14px;flex-wrap:wrap;font-size:12px;color:var(--muted);margin-bottom:8px}
.legend i{display:inline-block;width:26px;height:0;border-top:2px solid var(--ink);vertical-align:middle;margin-right:5px}
.legend i.dash{border-top-style:dashed;border-top-color:var(--warn)}
.graph{width:100%;overflow:auto}
.graph svg{display:block;width:100%;height:auto;min-width:520px;font-family:inherit}
.graph .node{cursor:pointer}
.graph .node rect{fill:#fff;stroke:var(--line)}
.graph .node.center rect{fill:#13233a;stroke:#13233a}
.graph .node.center text{fill:#fff;font-weight:600}
.graph .node text{fill:var(--ink);font-size:11px}
.graph .node:hover rect{stroke:var(--accent)}
.graph .node.hub rect{fill:var(--soft);stroke:#9fc2ee}
.graph .node.outer rect{fill:#fafbfc;stroke-dasharray:3 3}
.graph .node.outer text{fill:var(--muted);font-size:10px}
.graph .edge{stroke:#8a97a8;stroke-width:1.2;fill:none}
.graph .edge.hub{stroke:var(--accent);stroke-width:1.6}
.graph .edge.fk{stroke:var(--ok);stroke-width:2}
.graph .edge.view{stroke:var(--accent);stroke-width:1.8}
.graph .edge.infer{stroke:var(--warn);stroke-width:1.4;stroke-dasharray:5 4}
.graph .elabel{fill:var(--muted);font-size:10px}
.uses,.issues{display:flex;flex-direction:column;gap:6px}
.use,.issue{display:flex;gap:10px;flex-wrap:wrap;align-items:baseline;padding:6px 8px;border:1px solid #f0f2f5;border-radius:6px;background:#fafbfc}
.use .where{color:var(--muted);font-size:12px}
.notes{margin:0;padding-left:18px;color:var(--muted);font-size:12.5px}
.notes li{margin-bottom:4px}
.noscript{padding:20px}
@media print{.brandbar{background:#fff;color:#000;border-bottom:1px solid #ccc}.brand-version,.brand-hint{color:#444}.side,.filters,.copy,.toggle,.search,.toast{display:none}.layout{display:block}.main{overflow:visible;padding:0}.panel{break-inside:avoid;border-color:#bbb}.scroll{max-height:none;overflow:visible}}
@media(max-width:860px){.kpis{grid-template-columns:repeat(3,minmax(0,1fr))}.layout{flex-direction:column}.side{width:auto;max-height:38vh;border-right:0;border-bottom:1px solid var(--line)}.toggle{margin-left:0}.copy{margin-left:0}}
"##;

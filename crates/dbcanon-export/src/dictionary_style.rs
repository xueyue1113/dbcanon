pub const STYLE: &str = r##"
:root{color-scheme:light;--ink:#0f1115;--muted:#4e5563;--line:rgba(15,23,42,.095);--line-sub:rgba(15,23,42,.06);--bg:#f4f6f8;--card:#ffffff;--glass:rgba(255,255,255,.68);--accent:#0b8f63;--accent-hover:#087752;--soft:rgba(11,143,99,.09);--warn:#be7407;--warn-bg:rgba(190,116,7,.10);--bad:#ce2a48;--bad-bg:rgba(206,42,72,.085);--ok:#0b8f63;--ok-bg:rgba(11,143,99,.10);--info:#2563eb;--info-bg:rgba(37,99,235,.09);--mono:"Cascadia Code","Cascadia Mono","SF Mono","JetBrains Mono","Consolas",ui-monospace,Menlo,monospace;--mesh:radial-gradient(560px 420px at 8% 10%,rgba(167,243,208,.32),transparent 62%),radial-gradient(480px 380px at 16% 88%,rgba(191,219,254,.36),transparent 64%),linear-gradient(145deg,#eef2f6 0%,#f5f7fa 50%,#eef4f2 100%)}
@media(prefers-color-scheme:dark){:root{color-scheme:dark;--ink:#f7f8f8;--muted:#a6aebc;--line:rgba(255,255,255,.09);--line-sub:rgba(255,255,255,.06);--bg:#0c0d0f;--card:#15161a;--glass:rgba(16,17,20,.72);--accent:#10b981;--accent-hover:#0ea572;--soft:rgba(16,185,129,.13);--warn:#fbbf24;--warn-bg:rgba(234,179,8,.12);--bad:#fb7185;--bad-bg:rgba(244,63,94,.12);--ok:#34d399;--ok-bg:rgba(16,185,129,.13);--info:#60a5fa;--info-bg:rgba(96,165,250,.12);--mesh:radial-gradient(520px 400px at 6% 10%,rgba(16,185,129,.14),transparent 60%),radial-gradient(460px 380px at 14% 92%,rgba(99,102,241,.11),transparent 62%),linear-gradient(160deg,#08090a 0%,#0a0b0d 60%,#07080a 100%)}}
*{box-sizing:border-box}
html,body{margin:0;height:100%}
body{background:var(--mesh);color:var(--ink);font:13.5px/1.55 -apple-system,BlinkMacSystemFont,"Segoe UI Variable Text","Segoe UI","SF Pro Text","Inter","Microsoft YaHei UI","PingFang SC","Microsoft YaHei",sans-serif;-webkit-font-smoothing:antialiased}
#app{display:flex;flex-direction:column;height:100vh}
.brandbar{display:flex;align-items:center;gap:8px;padding:6px 20px;background:var(--glass);backdrop-filter:blur(28px) saturate(185%);-webkit-backdrop-filter:blur(28px) saturate(185%);border-bottom:1px solid var(--line-sub);color:var(--muted);font-size:12px;flex:none}
.brand-logo{display:inline-flex;width:16px;height:16px}
.brand-svg{width:16px;height:16px;fill:none;stroke:var(--accent);stroke-width:1.6;stroke-linecap:round;stroke-linejoin:round}
.brand-name{font-weight:650;color:var(--ink);letter-spacing:-.01em}
.brand-version{color:var(--muted);font-family:var(--mono);font-size:11px}
.brand-hint{margin-left:auto;color:var(--muted)}
.top{display:flex;align-items:center;gap:16px;flex-wrap:wrap;padding:12px 20px;background:var(--glass);backdrop-filter:blur(28px) saturate(185%);-webkit-backdrop-filter:blur(28px) saturate(185%);border-bottom:1px solid var(--line);color:var(--ink)}
.brand{display:flex;flex-direction:column;min-width:220px}
.brand h1{margin:0;font-size:17px;font-weight:650;letter-spacing:-.02em}
.brand p{margin:0;font-size:12px;color:var(--muted)}
.search{flex:1 1 260px;min-width:200px;max-width:520px;padding:7px 12px;border:1px solid var(--line);border-radius:9px;background:var(--card);color:var(--ink);font-size:13.5px;outline:none;transition:border-color .15s,box-shadow .15s}
.search:focus{border-color:var(--accent);box-shadow:0 0 0 3px var(--soft)}
.toggle{margin-left:auto;padding:6px 12px;border:1px solid var(--line);border-radius:8px;background:var(--card);color:var(--ink);font-size:12.5px;font-weight:500;cursor:pointer}
.toggle:hover{border-color:var(--accent)}
.stats{padding:6px 20px;background:var(--card);border-bottom:1px solid var(--line-sub);color:var(--muted);font-size:12px}
.kpis{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:1px;background:var(--line-sub);border-bottom:1px solid var(--line)}
.kpi{display:flex;flex-direction:column;gap:2px;align-items:flex-start;padding:11px 16px;border:0;background:var(--card);color:inherit;font:inherit;text-align:left;cursor:default;transition:background .12s}
.kpi:disabled{opacity:1}
.kpi[data-f]{cursor:pointer}
.kpi[data-f]:hover{background:var(--soft)}
.kpi.on{background:var(--soft);box-shadow:inset 0 -2px 0 var(--accent)}
.kpi-v{font-size:20px;font-weight:650;line-height:1.15;letter-spacing:-.02em;font-variant-numeric:tabular-nums}
.kpi-k{font-size:11.5px;color:var(--muted)}
.kpi-sub{font-size:11px;color:var(--muted)}
.kpi.warn .kpi-v{color:var(--warn)}
.kpi.bad .kpi-v{color:var(--bad)}
.layout{display:flex;flex:1;min-height:0}
.side{width:270px;flex:none;border-right:1px solid var(--line);background:var(--glass);backdrop-filter:blur(36px) saturate(190%);-webkit-backdrop-filter:blur(36px) saturate(190%);display:flex;flex-direction:column;min-height:0}
.side-head{padding:8px 12px;font-size:12px;color:var(--muted);border-bottom:1px solid var(--line-sub)}
.side-list{overflow:auto;flex:1}
.filters{display:flex;gap:6px;flex-wrap:wrap;padding:8px 12px;border-bottom:1px solid var(--line-sub);background:transparent}
.filter{padding:3px 9px;border:1px solid var(--line);border-radius:999px;background:var(--card);font-size:12px;cursor:pointer;color:var(--muted);font-family:inherit}
.filter:hover{border-color:var(--accent);color:var(--ink)}
.filter.on{background:var(--soft);border-color:var(--accent);color:var(--accent);font-weight:600}
.gapdl{margin-left:auto;padding:3px 9px;border:1px solid var(--accent);border-radius:999px;background:var(--card);color:var(--accent);font-size:12px;cursor:pointer;font-family:inherit}
.gapdl:hover{background:var(--soft)}
.toast{position:fixed;left:50%;bottom:26px;transform:translateX(-50%) translateY(14px);padding:8px 18px;border-radius:999px;background:var(--ink);color:var(--card);font-size:12.5px;font-weight:500;opacity:0;pointer-events:none;transition:opacity .18s,transform .18s;z-index:9}
.toast.on{opacity:1;transform:translateX(-50%) translateY(0)}
.side-item{display:block;width:100%;text-align:left;padding:8px 12px;border:0;border-bottom:1px solid var(--line-sub);background:transparent;cursor:pointer;font:inherit;color:inherit;transition:background .12s}
.side-item:hover{background:var(--soft)}
.side-item.on{background:var(--soft);box-shadow:inset 2.5px 0 0 var(--accent)}
.side-name{display:block;font-family:var(--mono);font-size:12.5px;word-break:break-all}
.side-item.on .side-name{font-weight:600}
.side-meta{display:block;font-size:11.5px;color:var(--muted)}
.side-item.has-issue .side-meta{color:var(--warn)}
.side-more,.empty{padding:12px;color:var(--muted);font-size:12.5px}
.main{flex:1;overflow:auto;padding:24px 30px 64px;min-width:0;background:var(--card)}
.thead{display:flex;align-items:flex-start;gap:12px;flex-wrap:wrap}
.tname{margin:0;font-family:var(--mono);font-size:22px;font-weight:650;letter-spacing:-.02em;word-break:break-all}
.badges{display:flex;gap:6px;flex-wrap:wrap;align-items:center;padding-top:4px}
.badge{display:inline-block;padding:2px 8px;border-radius:6px;border:1px solid var(--line);font-size:11.5px;white-space:nowrap;background:var(--bg);color:var(--muted)}
.badge.view{color:var(--info);border-color:transparent;background:var(--info-bg)}
.badge.tmp,.badge.warn{color:var(--warn);border-color:transparent;background:var(--warn-bg)}
.badge.bad{color:var(--bad);border-color:transparent;background:var(--bad-bg)}
.badge.ok{color:var(--ok);border-color:transparent;background:var(--ok-bg)}
.badge.info{color:var(--info);border-color:transparent;background:var(--info-bg)}
.badge.sec-l1{color:var(--ok);border-color:transparent;background:var(--ok-bg);font-weight:600}
.badge.sec-l2{color:var(--info);border-color:transparent;background:var(--info-bg);font-weight:600}
.badge.sec-l3{color:var(--warn);border-color:transparent;background:var(--warn-bg);font-weight:600}
.badge.sec-l4{color:var(--bad);border-color:transparent;background:var(--bad-bg);font-weight:600}
.badge.pii{color:var(--bad);border-color:transparent;background:var(--bad-bg);font-weight:600}
.col-gov{display:flex;gap:4px;flex-wrap:wrap;margin-top:4px}
.copy{margin-left:auto;padding:6px 14px;border:1px solid transparent;border-radius:8px;background:var(--ink);color:var(--card);font-size:12.5px;font-weight:550;cursor:pointer}
.copy:hover{opacity:.88}
.copy.done{background:var(--ok);color:#fff}
.comment{margin:8px 0 0;color:var(--ink)}
.meta{margin:4px 0 0;color:var(--muted);font-size:12.5px}
.panel{margin-top:20px;background:var(--card);border:1px solid var(--line);border-radius:12px;overflow:hidden}
.panel h2{margin:0;padding:11px 16px;font-size:13.5px;font-weight:600;border-bottom:1px solid var(--line-sub);background:var(--bg);display:flex;gap:10px;align-items:baseline;flex-wrap:wrap}
.panel h2 small{font-weight:400;color:var(--muted);font-size:12px}
.panel .body{padding:14px 16px}
.scroll{max-height:460px;overflow:auto}
table.cols{width:100%;border-collapse:collapse}
.cols th{position:sticky;top:0;background:var(--bg);color:var(--muted);font-weight:600;font-size:11.5px;text-align:left;padding:8px 12px;border-bottom:1px solid var(--line);white-space:nowrap;z-index:1}
.cols td{padding:9px 12px;border-bottom:1px solid var(--line-sub);vertical-align:top}
.cols tr:hover td{background:var(--soft)}
.cols tr.hit td{background:var(--warn-bg)}
.mono{font-family:var(--mono);font-size:12px;word-break:break-all}
.muted{color:var(--muted)}
.miss{color:var(--bad);font-size:12px}
.src{font-size:11.5px;color:var(--muted);white-space:nowrap}
.pbar{display:inline-block;width:72px;height:5px;border-radius:99px;background:var(--line);vertical-align:middle;overflow:hidden}
.pbar i{display:block;height:100%;background:var(--accent)}
.chips{display:flex;flex-wrap:wrap;gap:4px;margin-top:3px}
.chip{padding:1px 6px;border:1px solid var(--line);border-radius:5px;background:var(--bg);font-family:var(--mono);font-size:11px;word-break:break-all}
.legend{display:flex;gap:14px;flex-wrap:wrap;font-size:12px;color:var(--muted);margin-bottom:8px}
.legend i{display:inline-block;width:26px;height:0;border-top:2px solid var(--ink);vertical-align:middle;margin-right:5px}
.legend i.dash{border-top-style:dashed;border-top-color:var(--warn)}
.graph{width:100%;overflow:auto}
.graph svg{display:block;width:100%;height:auto;min-width:520px;font-family:inherit}
.graph .node{cursor:pointer}
.graph .node rect{fill:var(--card);stroke:var(--line)}
.graph .node.center rect{fill:var(--ink);stroke:var(--ink)}
.graph .node.center text{fill:var(--card);font-weight:600}
.graph .node text{fill:var(--ink);font-size:11px}
.graph .node:hover rect{stroke:var(--accent)}
.graph .node.hub rect{fill:var(--soft);stroke:var(--accent)}
.graph .node.outer rect{fill:var(--bg);stroke-dasharray:3 3}
.graph .node.outer text{fill:var(--muted);font-size:10px}
.graph .edge{stroke:var(--muted);stroke-width:1.2;fill:none;opacity:.65}
.graph .edge.hub{stroke:var(--accent);stroke-width:1.6;opacity:1}
.graph .edge.fk{stroke:var(--ok);stroke-width:2;opacity:1}
.graph .edge.view{stroke:var(--info);stroke-width:1.8;opacity:1}
.graph .edge.infer{stroke:var(--warn);stroke-width:1.4;stroke-dasharray:5 4;opacity:1}
.graph .elabel{fill:var(--muted);font-size:10px}
.uses,.issues{display:flex;flex-direction:column;gap:6px}
.use,.issue{display:flex;gap:10px;flex-wrap:wrap;align-items:baseline;padding:7px 10px;border:1px solid var(--line-sub);border-radius:8px;background:var(--bg)}
.use .where{color:var(--muted);font-size:12px}
.notes{margin:0;padding-left:18px;color:var(--muted);font-size:12.5px}
.notes li{margin-bottom:4px}
.noscript{padding:20px}
@media print{.brandbar{background:#fff;color:#000;border-bottom:1px solid #ccc}.brand-version,.brand-hint{color:#444}.side,.filters,.copy,.toggle,.search,.toast{display:none}.layout{display:block}.main{overflow:visible;padding:0}.panel{break-inside:avoid;border-color:#bbb}.scroll{max-height:none;overflow:visible}}
@media(max-width:860px){.kpis{grid-template-columns:repeat(3,minmax(0,1fr))}.layout{flex-direction:column}.side{width:auto;max-height:38vh;border-right:0;border-bottom:1px solid var(--line)}.toggle{margin-left:0}.copy{margin-left:0}}
.prange{margin-top:4px;font-size:11.5px;line-height:1.4;color:var(--muted)}
.prange code{font-family:var(--mono);font-size:11px;padding:1px 5px;border-radius:5px;background:var(--surface-soft,rgba(0,0,0,.04));color:var(--ink)}
.pdist{margin-top:5px;display:flex;flex-direction:column;gap:3px;min-width:136px;max-width:210px}
.pdist-row{display:grid;grid-template-columns:minmax(0,1fr) 44px 30px;align-items:center;gap:6px;font-size:11px}
.pdist-val{font-family:var(--mono);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--ink)}
.pdist-track{height:5px;border-radius:999px;background:var(--line,rgba(0,0,0,.08));overflow:hidden;display:block}
.pdist-fill{display:block;height:100%;border-radius:999px;background:var(--accent,#007aff)}
.pdist-pct{font-family:var(--mono);font-size:10.5px;color:var(--muted);text-align:right;font-variant-numeric:tabular-nums}
.chip.sample{border-style:dashed;opacity:.9}
.view-switch{display:inline-flex;padding:2px;border-radius:9px;background:var(--surface-soft,rgba(0,0,0,.05));border:1px solid var(--line);gap:2px}
.vtab{border:0;background:transparent;color:var(--muted);font:inherit;font-size:12px;font-weight:500;padding:5px 11px;border-radius:7px;cursor:pointer;transition:all .15s ease}
.vtab.on{background:var(--panel,#fff);color:var(--ink);box-shadow:0 1px 3px rgba(0,0,0,.08)}
.sample-tbl td{max-width:180px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.er-toolbar{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px;margin-bottom:12px}
.er-domains,.er-controls{display:flex;flex-wrap:wrap;align-items:center;gap:6px}
.er-check{font-size:12px;color:var(--muted);display:inline-flex;align-items:center;gap:5px;margin-right:4px;cursor:pointer}
.er-wrap{border:1px solid var(--line);border-radius:12px;background:var(--panel);overflow:hidden}
.er-legend{display:flex;flex-wrap:wrap;gap:14px;align-items:center;padding:10px 14px;border-bottom:1px solid var(--line-sub,var(--line));font-size:12px;color:var(--muted)}
.er-legend .dot{display:inline-block;width:14px;height:2px;vertical-align:middle;margin-right:6px;border-radius:2px}
.er-legend .dot.fk{background:var(--accent,#007aff)}
.er-legend .dot.view{background:#0d9488}
.er-legend .dot.infer{border-top:2px dashed var(--muted);height:0}
.er-canvas{overflow:auto;max-height:66vh;padding:12px;background:var(--bg)}
.er-edge{fill:none;stroke-width:1.6;opacity:.75}
.er-edge.fk{stroke:var(--accent,#007aff)}
.er-edge.view{stroke:#0d9488}
.er-edge.infer{stroke:var(--muted);stroke-dasharray:4 4;opacity:.45}
.er-node{cursor:pointer}
.er-node rect{fill:var(--panel,#fff);stroke:var(--line);stroke-width:1.2;transition:stroke .15s ease}
.er-node:hover rect,.er-node.active rect{stroke:var(--accent,#007aff);stroke-width:1.8}
.er-title{font-family:var(--mono);font-size:12.5px;font-weight:600;fill:var(--ink)}
.er-sub{font-size:11px;fill:var(--muted)}
.er-dom{font-size:10.5px;fill:var(--accent,#007aff);opacity:.85}
.tactions{display:inline-flex;align-items:center;gap:6px;margin-left:auto}
.tactions .copy{margin-left:0}
.copy.ghost{background:var(--panel,#fff);color:var(--ink);border:1px solid var(--line)}
.copy.ghost:hover{border-color:var(--accent,#007aff);color:var(--accent,#007aff)}
:root[data-theme="dark"]{--bg:#08090a;--panel:#0f1011;--surface-soft:rgba(255,255,255,.04);--ink:#f7f8f8;--muted:#8a8f98;--line:rgba(255,255,255,.08);--line-sub:rgba(255,255,255,.05);--accent:#5e6ad2;--brand:#f7f8f8}
:root[data-theme="dark"] body{background:#08090a;color:#f7f8f8}
:root[data-theme="dark"] .brandbar{background:rgba(15,16,17,.82);border-bottom-color:rgba(255,255,255,.08)}
:root[data-theme="dark"] .top,:root[data-theme="dark"] .side,:root[data-theme="dark"] .panel,:root[data-theme="dark"] .kpi{background:rgba(15,16,17,.9);border-color:rgba(255,255,255,.08)}
:root[data-theme="dark"] .search,:root[data-theme="dark"] .toggle,:root[data-theme="dark"] .filter,:root[data-theme="dark"] .gapdl,:root[data-theme="dark"] .copy.ghost{background:#191a1b;color:#f7f8f8;border-color:rgba(255,255,255,.1)}
:root[data-theme="dark"] .vtab.on{background:#191a1b;color:#f7f8f8}
:root[data-theme="dark"] .er-node rect{fill:#141517;stroke:rgba(255,255,255,.12)}
.insight-bar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-top:10px;padding:9px 12px;border:1px solid var(--line);border-radius:10px;background:var(--bg);font-size:12px}
.alert-pill{display:inline-flex;align-items:center;gap:4px;padding:2px 7px;border-radius:6px;font-size:11px;font-weight:550;white-space:nowrap}
.alert-high{color:var(--bad);background:var(--bad-bg)}
.alert-med{color:var(--warn);background:var(--warn-bg)}
.alert-info{color:var(--info);background:var(--info-bg)}
.sql-tabs{display:flex;gap:6px;align-items:center;flex-wrap:wrap;margin-bottom:8px}
.sql-block{margin:0;padding:12px 14px;border-radius:9px;border:1px solid var(--line);background:var(--bg);font-family:var(--mono);font-size:12px;line-height:1.5;overflow:auto;white-space:pre}
.col-filters{display:flex;flex-wrap:wrap;gap:6px;padding:10px 14px;border-bottom:1px solid var(--line)}
.sql-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-top:10px}
.sql-head .meta{margin:0}
tr.col-target td{background:color-mix(in srgb,var(--accent) 14%,transparent)}
@media print{
.brandbar,.side,.view-switch,.tactions,.toggle,.search,.col-filters,.toast,.kpis{display:none!important}
.layout{display:block!important}
.main{padding:0!important}
.panel{break-inside:avoid;box-shadow:none!important;border:1px solid #d1d5db!important}
tr{break-inside:avoid}
}
.col-link-btn{border:none;background:transparent;color:var(--muted);cursor:pointer;padding:0 3px;font-size:11px;opacity:.55}.col-link-btn:hover{opacity:1;color:var(--accent)}
.col-filter{border:1px solid var(--line);background:var(--surface);color:var(--muted);border-radius:999px;padding:3px 9px;font-size:11px;cursor:pointer}.col-filter.on{background:var(--accent);border-color:var(--accent);color:#fff}
"##;

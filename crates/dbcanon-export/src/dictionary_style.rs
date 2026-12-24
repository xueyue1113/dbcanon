pub const STYLE: &str = r##"
:root,:root[data-theme="light"]{color-scheme:light;--ink:#0F1115;--muted:#5E6778;--line:rgba(15,23,42,.10);--line-sub:rgba(15,23,42,.06);--bg:#ECF1F7;--card:#FFFFFF;--panel:#FFFFFF;--surface:#F8FAFC;--surface-soft:rgba(15,23,42,.045);--sel:rgba(15,23,42,.065);--glass:rgba(252,254,255,.78);--accent:#0B825A;--accent-hover:#086F4D;--soft:rgba(11,130,90,.10);--warn:#B45309;--warn-bg:rgba(180,83,9,.10);--bad:#CE2A48;--bad-bg:rgba(206,42,72,.085);--ok:#0B825A;--ok-bg:rgba(11,130,90,.10);--info:#1D5BD6;--info-bg:rgba(29,91,214,.10);--mono:"Cascadia Code","Cascadia Mono","SF Mono","JetBrains Mono","Consolas",ui-monospace,Menlo,monospace;--mesh:radial-gradient(720px 560px at 8% 10%,rgba(147,197,253,.30),transparent 60%),radial-gradient(620px 520px at 18% 90%,rgba(167,243,208,.28),transparent 62%),radial-gradient(540px 440px at 92% 14%,rgba(199,210,254,.26),transparent 60%),linear-gradient(150deg,#E8EFF7 0%,#F1F5FA 52%,#EBF2F1 100%)}
:root[data-theme="dark"]{color-scheme:dark;--ink:#F2F5FA;--muted:#95A2B8;--line:rgba(255,255,255,.11);--line-sub:rgba(255,255,255,.07);--bg:#0B0E14;--card:#161C26;--panel:#161C26;--surface:#1E2533;--surface-soft:rgba(255,255,255,.055);--sel:rgba(255,255,255,.09);--glass:rgba(17,22,31,.78);--accent:#22C58B;--accent-hover:#34D399;--soft:rgba(34,197,139,.14);--warn:#F59E0B;--warn-bg:rgba(245,158,11,.14);--bad:#FB7185;--bad-bg:rgba(244,63,94,.14);--ok:#34D399;--ok-bg:rgba(16,185,129,.14);--info:#60A5FA;--info-bg:rgba(96,165,250,.14);--mesh:radial-gradient(720px 540px at 8% 12%,rgba(56,189,248,.10),transparent 58%),radial-gradient(640px 520px at 18% 92%,rgba(16,185,129,.10),transparent 60%),linear-gradient(155deg,#0B0E14 0%,#0F141E 54%,#0B0F16 100%)}
:root[data-accent="emerald"],:root[data-theme="light"][data-accent="emerald"]{--accent:#0B825A;--accent-hover:#086F4D;--soft:rgba(11,130,90,.10)}
:root[data-theme="dark"][data-accent="emerald"]{--accent:#22C58B;--accent-hover:#34D399;--soft:rgba(34,197,139,.14)}
:root[data-accent="sapphire"],:root[data-theme="light"][data-accent="sapphire"]{--accent:#1D5BD6;--accent-hover:#1749B2;--soft:rgba(29,91,214,.10)}
:root[data-theme="dark"][data-accent="sapphire"]{--accent:#60A5FA;--accent-hover:#93C5FD;--soft:rgba(96,165,250,.14)}
:root[data-accent="graphite"],:root[data-theme="light"][data-accent="graphite"]{--accent:#27303F;--accent-hover:#19202B;--soft:rgba(39,48,63,.08)}
:root[data-theme="dark"][data-accent="graphite"]{--accent:#DCE4F2;--accent-hover:#FFFFFF;--soft:rgba(220,228,242,.10)}
:root[data-accent="amber"],:root[data-theme="light"][data-accent="amber"]{--accent:#B45309;--accent-hover:#92400E;--soft:rgba(180,83,9,.10)}
:root[data-theme="dark"][data-accent="amber"]{--accent:#F59E0B;--accent-hover:#FBBF24;--soft:rgba(245,158,11,.14)}
*{box-sizing:border-box}
html,body{margin:0;height:100%}
body{background:var(--mesh);color:var(--ink);font:13px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI Variable Text","Segoe UI","SF Pro Text","Inter","Microsoft YaHei UI","PingFang SC","HarmonyOS Sans SC","Microsoft YaHei",sans-serif;-webkit-font-smoothing:antialiased}
#app{display:flex;flex-direction:column;height:100vh}
.top.brandbar{display:flex;align-items:center;gap:12px;height:52px;padding:0 16px;background:var(--glass);backdrop-filter:blur(24px) saturate(180%);-webkit-backdrop-filter:blur(24px) saturate(180%);border-bottom:1px solid var(--line);color:var(--ink);flex:none;overflow:hidden}
.brand-id{display:inline-flex;align-items:center;gap:8px;flex:none;min-width:0}
.brand-logo{display:inline-flex;align-items:center;justify-content:center;width:22px;height:22px;flex:none}
.brand-svg{display:block;width:22px;height:22px;border-radius:6px}
.brand-name{font-weight:650;font-size:13.5px;color:var(--ink);letter-spacing:-.01em;white-space:nowrap}
.brand-title{font-size:12.5px;color:var(--muted);white-space:nowrap;border-left:1px solid var(--line);padding-left:8px}
.brand-version{color:var(--muted);font-family:var(--mono);font-size:11px;white-space:nowrap}
.search{flex:1 1 200px;min-width:140px;max-width:400px;height:32px;padding:0 12px;border:1px solid var(--line);border-radius:8px;background:var(--card);color:var(--ink);font-size:12.5px;outline:none;transition:border-color .14s,box-shadow .14s}
.search:focus{border-color:var(--accent);box-shadow:0 0 0 3px var(--soft)}
.top-tools{display:inline-flex;align-items:center;gap:6px;margin-left:auto;flex:none}
.accent-swatches{display:inline-flex;align-items:center;gap:4px;padding:3px 6px;border-radius:999px;border:1px solid var(--line);background:var(--surface-soft)}
.accent-dot{width:13px;height:13px;border-radius:999px;border:1.5px solid transparent;padding:0;cursor:pointer;background:var(--sw)}
.accent-dot.on{border-color:var(--ink);transform:scale(1.12)}
.accent-dot[data-ac="emerald"]{--sw:#0B825A}
.accent-dot[data-ac="sapphire"]{--sw:#1D5BD6}
.accent-dot[data-ac="graphite"]{--sw:#475569}
.accent-dot[data-ac="amber"]{--sw:#B45309}
.toggle{height:30px;padding:0 10px;border:1px solid var(--line);border-radius:8px;background:var(--card);color:var(--ink);font-size:12px;font-weight:500;cursor:pointer;white-space:nowrap}
.toggle:hover{border-color:var(--accent)}
.stats{padding:5px 16px;background:var(--card);border-bottom:1px solid var(--line-sub);color:var(--muted);font-size:11.5px;flex:none}
.kpis{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:1px;background:var(--line-sub);border-bottom:1px solid var(--line);flex:none}
.kpi{display:flex;flex-direction:column;gap:2px;align-items:flex-start;padding:9px 14px;border:0;background:var(--card);color:inherit;font:inherit;text-align:left;cursor:default;transition:background .12s}
.kpi:disabled{opacity:1}
.kpi[data-f]{cursor:pointer}
.kpi[data-f]:hover{background:var(--surface-soft)}
.kpi.on{background:var(--sel);box-shadow:inset 0 -2px 0 var(--accent)}
.kpi-v{font-size:19px;font-weight:650;line-height:1.15;letter-spacing:-.02em;font-variant-numeric:tabular-nums}
.kpi-k{font-size:11.5px;color:var(--muted)}
.kpi-sub{font-size:11px;color:var(--muted)}
.kpi.warn .kpi-v{color:var(--warn)}
.kpi.bad .kpi-v{color:var(--bad)}
.layout{display:flex;flex:1;min-height:0}
.side{width:264px;flex:none;border-right:1px solid var(--line);background:var(--glass);backdrop-filter:blur(24px) saturate(180%);-webkit-backdrop-filter:blur(24px) saturate(180%);display:flex;flex-direction:column;min-height:0}
.side-head{padding:8px 12px;font-size:11.5px;color:var(--muted);border-bottom:1px solid var(--line-sub)}
.side-list{overflow:auto;flex:1}
.filters{display:flex;gap:5px;flex-wrap:wrap;padding:8px 10px;border-bottom:1px solid var(--line-sub);background:transparent}
.filter{padding:2px 8px;border:1px solid var(--line);border-radius:999px;background:var(--card);font-size:11.5px;cursor:pointer;color:var(--muted);font-family:inherit}
.filter:hover{border-color:var(--accent);color:var(--ink)}
.filter.on{background:var(--sel);border-color:var(--accent);color:var(--ink);font-weight:600}
.gapdl{margin-left:auto;padding:2px 8px;border:1px solid var(--accent);border-radius:999px;background:var(--card);color:var(--accent);font-size:11.5px;cursor:pointer;font-family:inherit}
.gapdl:hover{background:var(--soft)}
.toast{position:fixed;left:50%;bottom:24px;transform:translateX(-50%) translateY(14px);padding:8px 16px;border-radius:999px;background:var(--ink);color:var(--card);font-size:12px;font-weight:500;opacity:0;pointer-events:none;transition:opacity .16s,transform .16s;z-index:20}
.toast.on{opacity:1;transform:translateX(-50%) translateY(0)}
.side-item{display:block;width:100%;text-align:left;padding:7px 12px;border:0;border-bottom:1px solid var(--line-sub);background:transparent;cursor:pointer;font:inherit;color:inherit;transition:background .12s}
.side-item:hover{background:var(--surface-soft)}
.side-item.on{background:var(--sel);box-shadow:inset 2.5px 0 0 var(--accent);color:var(--ink);font-weight:600}
.side-name{display:block;font-family:var(--mono);font-variant-ligatures:none;font-size:12px;word-break:break-all}
.side-meta{display:block;font-size:11px;color:var(--muted);font-weight:400}
.side-item.has-issue .side-meta{color:var(--warn)}
.side-more,.empty{padding:12px;color:var(--muted);font-size:12px}
.main{flex:1;overflow:auto;padding:20px 26px 56px;min-width:0;background:var(--card)}
.thead{display:flex;align-items:flex-start;gap:12px;flex-wrap:wrap}
.tname{margin:0;font-family:var(--mono);font-variant-ligatures:none;font-size:21px;font-weight:650;letter-spacing:-.02em;word-break:break-all}
.badges{display:flex;gap:6px;flex-wrap:wrap;align-items:center;padding-top:3px}
.badge{display:inline-block;padding:2px 8px;border-radius:6px;border:1px solid var(--line);font-size:11px;white-space:nowrap;background:var(--surface);color:var(--muted)}
.badge.view{color:var(--info);border-color:transparent;background:var(--info-bg)}
.badge.tmp,.badge.warn{color:var(--warn);border-color:transparent;background:var(--warn-bg)}
.badge.bad{color:var(--bad);border-color:transparent;background:var(--bad-bg)}
.badge.ok{color:var(--ok);border-color:transparent;background:var(--ok-bg)}
.badge.info{color:var(--info);border-color:transparent;background:var(--info-bg)}
.badge.sec-l1{color:var(--ok);border-color:transparent;background:var(--ok-bg);font-weight:600}
.badge.sec-l2{color:var(--info);border-color:transparent;background:var(--info-bg);font-weight:600}
.badge.sec-l3{color:var(--warn);border:1px solid color-mix(in srgb,var(--warn) 34%,transparent);background:var(--warn-bg);font-weight:650}
.badge.sec-l4{color:var(--bad);border:1px solid color-mix(in srgb,var(--bad) 38%,transparent);background:var(--bad-bg);font-weight:650}
.badge.pii{color:var(--bad);border:1px solid color-mix(in srgb,var(--bad) 32%,transparent);background:var(--bad-bg);font-weight:650}
.col-gov{display:flex;gap:4px;flex-wrap:wrap;margin-top:4px}
.copy{padding:5px 12px;border:1px solid transparent;border-radius:8px;background:var(--accent);color:#FFFFFF;font-size:12px;font-weight:550;cursor:pointer}
:root[data-theme="dark"] .copy{color:#0B0E14}
.copy:hover{background:var(--accent-hover)}
.copy.done{background:var(--ok);color:#FFFFFF}
:root[data-theme="dark"] .copy.done{color:#0B0E14}
.comment{margin:8px 0 0;color:var(--ink)}
.meta{margin:4px 0 0;color:var(--muted);font-size:12px}
.panel{margin-top:16px;background:var(--panel);border:1px solid var(--line);border-radius:12px;overflow:hidden}
.panel h2{margin:0;padding:10px 14px;font-size:13px;font-weight:600;border-bottom:1px solid var(--line-sub);background:var(--surface);display:flex;gap:10px;align-items:baseline;flex-wrap:wrap}
.panel h2 small{font-weight:400;color:var(--muted);font-size:11.5px}
.panel .body{padding:12px 14px}
.scroll{max-height:460px;overflow:auto}
table.cols{width:100%;border-collapse:collapse}
.cols thead{display:table-header-group}
.cols th{position:sticky;top:0;background:var(--surface);color:var(--muted);font-weight:600;font-size:11.5px;text-align:left;padding:7px 12px;border-bottom:1px solid var(--line);white-space:nowrap;z-index:1}
.cols td{padding:7px 12px;border-bottom:1px solid var(--line-sub);vertical-align:top}
.cols tr:hover td{background:var(--surface-soft)}
.cols tr.hit td{background:var(--warn-bg)}
.cols tr.row-sec-l3 td:first-child{box-shadow:inset 2.5px 0 0 var(--warn)}
.cols tr.row-sec-l4 td:first-child,.cols tr.row-pii td:first-child{box-shadow:inset 2.5px 0 0 var(--bad)}
.cols tr.row-sec-l4 td{background:color-mix(in srgb,var(--bad-bg) 52%,transparent)}
.cols tr.row-sec-l3 td{background:color-mix(in srgb,var(--warn-bg) 45%,transparent)}
.mono{font-family:var(--mono);font-size:12px;word-break:break-all}
.muted{color:var(--muted)}
.miss{color:var(--bad);font-size:12px}
.src{font-size:11.5px;color:var(--muted);white-space:nowrap}
.pbar{display:inline-block;width:68px;height:5px;border-radius:99px;background:var(--line);vertical-align:middle;overflow:hidden}
.pbar i{display:block;height:100%;background:var(--accent)}
.chips{display:flex;flex-wrap:wrap;gap:4px;margin-top:3px}
.chip{padding:1px 6px;border:1px solid var(--line);border-radius:5px;background:var(--surface);font-family:var(--mono);font-size:11px;word-break:break-all}
.legend{display:flex;gap:14px;flex-wrap:wrap;font-size:11.5px;color:var(--muted);margin-bottom:8px}
.legend i{display:inline-block;width:24px;height:0;border-top:2px solid var(--ink);vertical-align:middle;margin-right:5px}
.legend i.dash{border-top-style:dashed;border-top-color:var(--warn)}
.graph,.mini-lineage{width:100%;overflow:auto}
.graph svg,.mini-lineage svg{display:block;width:100%;height:auto;font-family:inherit}
.graph svg{min-width:520px}
.mini-lineage svg{max-width:760px}
.graph .node,.mini-lineage .node{cursor:pointer}
.graph .node rect,.mini-lineage .node rect{fill:var(--surface);stroke:var(--line)}
.graph .node.center rect,.mini-lineage .node.center rect{fill:var(--accent);stroke:var(--accent)}
.graph .node.center text,.mini-lineage .node.center text{fill:#FFFFFF;font-weight:600}
:root[data-theme="dark"] .graph .node.center text,:root[data-theme="dark"] .mini-lineage .node.center text{fill:#0B0E14}
.graph .node text,.mini-lineage .node text{fill:var(--ink);font-size:11px}
.graph .node:hover rect,.mini-lineage .node:hover rect{stroke:var(--accent);stroke-width:2}
.mini-lineage .node rect{transition:stroke .14s ease,stroke-width .14s ease,fill .14s ease}
.mini-lineage .node.up:hover rect,.mini-lineage .node.dn:hover rect{fill:var(--sel);stroke:var(--accent)}
.graph .node.hub rect,.mini-lineage .node.up rect,.mini-lineage .node.dn rect{fill:var(--soft);stroke:var(--accent)}
.graph .node.outer rect{fill:var(--bg);stroke-dasharray:3 3}
.graph .node.outer text{fill:var(--muted);font-size:10px}
.graph .edge,.mini-lineage .edge{stroke:var(--muted);stroke-width:1.3;fill:none;opacity:.75}
.graph .edge.hub,.mini-lineage .edge.lin{stroke:var(--accent);stroke-width:1.6;opacity:1}
.graph .edge.fk{stroke:var(--ok);stroke-width:2;opacity:1}
.graph .edge.view{stroke:var(--info);stroke-width:1.8;opacity:1}
.graph .edge.infer{stroke:var(--warn);stroke-width:1.4;stroke-dasharray:5 4;opacity:1}
.graph .elabel{fill:var(--muted);font-size:10px}
.uses,.issues{display:flex;flex-direction:column;gap:6px}
.use,.issue{display:flex;gap:10px;flex-wrap:wrap;align-items:baseline;padding:6px 10px;border:1px solid var(--line-sub);border-radius:8px;background:var(--surface)}
.use .where{color:var(--muted);font-size:12px}
.notes{margin:0;padding-left:18px;color:var(--muted);font-size:12px}
.notes li{margin-bottom:4px}
.noscript{padding:20px}
.prange{margin-top:4px;font-size:11.5px;line-height:1.4;color:var(--muted)}
.prange code{font-family:var(--mono);font-size:11px;padding:1px 5px;border-radius:5px;background:var(--surface-soft);color:var(--ink)}
.pdist{margin-top:5px;display:flex;flex-direction:column;gap:3px;min-width:136px;max-width:210px}
.pdist-row{display:grid;grid-template-columns:minmax(0,1fr) 44px 30px;align-items:center;gap:6px;font-size:11px}
.pdist-val{font-family:var(--mono);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--ink)}
.pdist-track{height:5px;border-radius:999px;background:var(--line);overflow:hidden;display:block}
.pdist-fill{display:block;height:100%;border-radius:999px;background:var(--accent)}
.pdist-pct{font-family:var(--mono);font-size:10.5px;color:var(--muted);text-align:right;font-variant-numeric:tabular-nums}
.chip.sample{border-style:dashed;opacity:.9}
.view-switch,.mode-switch{display:inline-flex;padding:2px;border-radius:8px;background:var(--surface-soft);border:1px solid var(--line);gap:2px}
.vtab{border:0;background:transparent;color:var(--muted);font:inherit;font-size:11.5px;font-weight:500;padding:4px 9px;border-radius:6px;cursor:pointer;white-space:nowrap;transition:all .14s ease}
.vtab.on{background:var(--card);color:var(--ink);box-shadow:0 1px 2px rgba(0,0,0,.10)}
.sample-tbl td{max-width:180px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.er-toolbar{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px;margin-bottom:12px}
.er-domains,.er-controls{display:flex;flex-wrap:wrap;align-items:center;gap:6px}
.er-check{font-size:12px;color:var(--muted);display:inline-flex;align-items:center;gap:5px;margin-right:4px;cursor:pointer}
.er-wrap{border:1px solid var(--line);border-radius:12px;background:var(--panel);overflow:hidden}
.er-legend{display:flex;flex-wrap:wrap;gap:14px;align-items:center;padding:10px 14px;border-bottom:1px solid var(--line-sub);font-size:12px;color:var(--muted)}
.er-legend .dot{display:inline-block;width:14px;height:2px;vertical-align:middle;margin-right:6px;border-radius:2px}
.er-legend .dot.fk{background:var(--accent)}
.er-legend .dot.view{background:var(--info)}
.er-legend .dot.infer{border-top:2px dashed var(--muted);height:0}
.er-canvas{overflow:auto;max-height:66vh;padding:12px;background:var(--bg)}
.er-edge{fill:none;stroke-width:1.6;opacity:.75}
.er-edge.fk{stroke:var(--accent)}
.er-edge.view{stroke:var(--info)}
.er-edge.infer{stroke:var(--muted);stroke-dasharray:4 4;opacity:.45}
.er-node{cursor:pointer}
.er-node rect{fill:var(--surface);stroke:var(--line);stroke-width:1.2;transition:stroke .14s ease}
.er-node:hover rect,.er-node.active rect{stroke:var(--accent);stroke-width:1.8}
.er-title{font-family:var(--mono);font-size:12.5px;font-weight:600;fill:var(--ink)}
.er-sub{font-size:11px;fill:var(--muted)}
.er-dom{font-size:10.5px;fill:var(--accent);opacity:.85}
.tactions{display:inline-flex;align-items:center;gap:6px;margin-left:auto}
.copy.ghost{background:var(--surface);color:var(--ink);border:1px solid var(--line)}
.copy.ghost:hover{border-color:var(--accent);color:var(--accent)}
.insight-bar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-top:10px;padding:8px 12px;border:1px solid var(--line);border-radius:10px;background:var(--surface);font-size:12px}
.alert-pill{display:inline-flex;align-items:center;gap:4px;padding:2px 7px;border-radius:6px;font-size:11px;font-weight:550;white-space:nowrap}
.alert-high{color:var(--bad);background:var(--bad-bg)}
.alert-med{color:var(--warn);background:var(--warn-bg)}
.alert-info{color:var(--info);background:var(--info-bg)}
.sql-block{margin:0;padding:10px 12px;border-radius:9px;border:1px solid var(--line);background:var(--surface);font-family:var(--mono);font-size:12px;line-height:1.5;overflow:auto;white-space:pre}
.col-filters{display:flex;flex-wrap:wrap;gap:6px;padding:8px 14px;border-bottom:1px solid var(--line-sub)}
tr.col-target td{background:color-mix(in srgb,var(--accent) 14%,transparent)}
.col-link-btn{border:none;background:transparent;color:var(--muted);cursor:pointer;padding:0 3px;font-size:11px;opacity:.55}
.col-link-btn:hover{opacity:1;color:var(--accent)}
.col-filter{border:1px solid var(--line);background:var(--surface);color:var(--muted);border-radius:999px;padding:2px 9px;font-size:11px;cursor:pointer}
.col-filter.on{background:var(--accent);border-color:var(--accent);color:#FFFFFF}
:root[data-theme="dark"] .col-filter.on{color:#0B0E14}
.cmdk-mask{position:fixed;inset:0;background:rgba(11,14,20,.48);display:none;align-items:flex-start;justify-content:center;padding-top:10vh;z-index:40}
.cmdk-mask.open{display:flex}
.cmdk-box{width:min(620px,92vw);border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:0 24px 64px rgba(0,0,0,.35);overflow:hidden}
.cmdk-input{width:100%;padding:13px 16px;border:0;border-bottom:1px solid var(--line);background:transparent;color:var(--ink);font-size:14px;outline:none}
.cmdk-list{max-height:360px;overflow:auto;padding:6px;scroll-padding-block:6px}
.cmdk-item{display:flex;flex-direction:column;gap:2px;width:100%;text-align:left;border:0;border-radius:8px;padding:8px 10px;background:transparent;color:var(--ink);cursor:pointer}
.cmdk-item:hover,.cmdk-item.on{background:var(--sel);box-shadow:inset 2.5px 0 0 var(--accent)}
.cmdk-item-top{display:flex;align-items:center;gap:8px;font-family:var(--mono);font-size:12.5px;font-weight:600}
.cmdk-item-sub{font-size:11.5px;color:var(--muted)}
@media(max-width:960px){.top.brandbar{height:auto;flex-wrap:wrap;padding:8px 12px}.brand-title,.accent-swatches{display:none}.layout{flex-direction:column}.side{width:auto;max-height:36vh;border-right:0;border-bottom:1px solid var(--line)}}
@media print{
body{background:#FFFFFF;color:#0F1115}
#app{height:auto;display:block}
.top,.brandbar,.side,.view-switch,.mode-switch,.accent-swatches,.tactions,.toggle,.search,.col-filters,.toast,.kpis,.cmdk-mask{display:none!important}
.layout{display:block!important}
.main{overflow:visible!important;padding:0!important;background:#FFFFFF!important}
.panel{break-inside:avoid;box-shadow:none!important;border:1px solid #CBD5E1!important;margin-top:12px}
.scroll{max-height:none!important;overflow:visible!important}
.cols thead{display:table-header-group}
.cols th{position:static;background:#F1F5F9;color:#0F1115;border-bottom:1px solid #94A3B8}
tr{break-inside:avoid;page-break-inside:avoid}
}
"##;

pub const SCRIPT: &str = r##"(function(){
'use strict';
var data=JSON.parse(document.getElementById('dbcanon-data').textContent);
window.__DBCANON_DICT__=data;
var T={
zh:{title:'离线数据字典',sub:'单文件离线版 · 搜索、关联与下游引用都在本文件内完成',search:'搜索表名、字段名或注释',cmdkPlaceholder:'模糊搜索表名、注释、业务说明、字段、分层或问题…',cmdkEmpty:'没有匹配的条目',tables:'表与视图',noMatch:'没有匹配的表，换个关键词试试',more:'还有 {n} 张表未列出，请缩小搜索范围',table:'表',view:'视图',tmp:'临时表',copy:'复制给 AI',copyDdl:'复制 DDL',sqlTitle:'分析师即用 SQL',sqlPreview:'安全预览',sqlKpi:'KPI 聚合',sqlJoin:'关联模板',copySql:'复制 SQL',grainLabel:'粒度',filterLabel:'常用过滤',alertLabel:'质量告警',roleLabel:'角色',cfAll:'全部字段',cfKeys:'键字段',cfTime:'时间字段',cfPii:'脱敏/密级',cfMiss:'缺注释',cfAlert:'有告警',copyColLink:'复制字段链接',themeDark:'深色',themeLight:'浅色',audDev:'研发模式',audBiz:'业务模式',lineageTitle:'上下游血缘迷你图',lineageUp:'上游',lineageDown:'下游',lineageNone:'当前表暂无已知上下游血缘边',lineageJump:'点击节点跳转至对应表',layerLabel:'分层',copied:'已复制',copyFailed:'复制失败，请手动选择文本',fields:'字段',comment:'注释',type:'类型',nullable:'可空',key:'键',source:'注释来源',status:'口径状态',profile:'画像',yes:'是',no:'否',pk:'主键',uq:'唯一',none:'—',miss:'缺注释',unassigned:'未归类',confirmed:'已确认',inferred:'推断',pending:'待确认',conflict:'冲突',srcDb:'源库',srcHuman:'人工',srcAi:'AI 建议',profileDone:'空值率与去重数来自只读采样，不包含任何数据行',profilePending:'画像下一阶段：本次未采集空值率与去重数',nullRate:'空值率',distinct:'去重数',values:'低基数取值（已脱敏）',range:'值域',samples:'常见值（已脱敏）',enumDist:'枚举分布',viewDetail:'表详情',viewEr:'全局 ER 图',erAllDomains:'全部业务域',erShowInfer:'显示同名推断',erEmpty:'当前筛选范围内暂无可绘制的表节点',erHint:'点击任意表卡片可跳转到该表详情',sampleTitle:'脱敏样例值预览',sampleNote:'基于字段画像与脱敏规则生成的代表性取值矩阵，不含原始明细行',fieldsCount:'{n} 个字段',missCount:'{n} 个缺注释',issueCount:'{n} 个问题',noComment:'这张表没有表注释',relations:'关联',noRel:'未发现可画的关联：没有外键数据，也没有同名的键字段',legendFk:'实线：外键',legendView:'实线：视图引用（已解析）',legendInfer:'虚线：同名字段推断（未确认）',outer:'外圈：2 跳邻居',omitted:'另有 {n} 个关联未画出',clickHint:'点击节点可跳到那张表',downstream:'下游引用',noDown:'已解析的视图与 SQL 文件里没有引用这张表',kindView:'视图',kindFile:'SQL 文件',kindRoutine:'例程',line:'第 {n} 行',refCols:'被引用的字段',issues:'问题',noIssues:'这张表的字段没有记录在案的问题',open:'待处理',resolved:'已处置',high:'高',medium:'中',low:'低',involved:'涉及字段',notes:'说明',noteRel:'虚线关联只是根据“同名的键字段”推断，未经过确认；同名超过 20 张表的字段不参与推断，每张表最多画 12 个直接关联。',noteNoFk:'本次没有外键数据，实线只来自已解析的视图引用。',noteNoDs:'本次没有解析视图与 SQL 文件，因此没有下游引用。',noteDs:'下游引用只统计解析成功的查询；只有带表名或别名前缀的列才归到具体字段，不带前缀的列和 SELECT * 只计入表。',notePartial:'有 {n} 条非查询语句（如 INSERT … SELECT）只按 FROM 和 JOIN 定位了表，未归到字段。',noteFail:'有 {n} 个来源未能解析，未计入下游引用。',noteNoReg:'本次没有口径记录，字段不显示口径状态与问题。',copyHead:'表 {name}（{kind}）',copyComment:'表注释：{text}',copyCols:'字段：',copyRel:'关联：',copyDown:'下游引用：',copyInfer:'推断',copySource:'来源',noneText:'无',stats:'{t} 张表 · {v} 个视图 · {f} 个字段 · {m} 个字段缺注释 · {mc} 张表缺表注释 · {i} 个记录在案的问题',generated:'生成时间 {time} · 来源 {source}'},
en:{title:'Offline Data Dictionary',sub:'Single-file offline edition · search, relations and downstream references all run inside this file',search:'Search tables, columns or comments',cmdkPlaceholder:'Fuzzy search table, comment, description, column, layer or issue…',cmdkEmpty:'No matching entries',tables:'Tables and views',noMatch:'No table matches, try another keyword',more:'{n} more tables not shown, narrow the search',table:'table',view:'view',tmp:'temporary',copy:'Copy for AI',copyDdl:'Copy DDL',sqlTitle:'Quick-Start SQL',sqlPreview:'Safe Preview',sqlKpi:'KPI Agg',sqlJoin:'JOIN Starter',copySql:'Copy SQL',grainLabel:'Grain',filterLabel:'Filters',alertLabel:'Quality Alerts',roleLabel:'Role',cfAll:'All',cfKeys:'Keys',cfTime:'Time',cfPii:'PII/Sec',cfMiss:'Missing',cfAlert:'Alerts',copyColLink:'Copy link',themeDark:'Dark',themeLight:'Light',audDev:'Dev mode',audBiz:'Business mode',lineageTitle:'Mini Lineage Graph',lineageUp:'Upstream',lineageDown:'Downstream',lineageNone:'No recorded upstream or downstream lineage edges',lineageJump:'Click a node to jump to that table',layerLabel:'Layer',copied:'Copied',copyFailed:'Copy failed, please select the text manually',fields:'Columns',comment:'Comment',type:'Type',nullable:'Nullable',key:'Key',source:'Comment source',status:'Status',profile:'Profile',yes:'yes',no:'no',pk:'PK',uq:'unique',none:'—',miss:'no comment',unassigned:'unassigned',confirmed:'Confirmed',inferred:'Inferred',pending:'Pending',conflict:'Conflict',srcDb:'Source DB',srcHuman:'Human',srcAi:'AI suggestion',profileDone:'Null rate and distinct counts come from read-only sampling and include no data rows',profilePending:'Profiling comes in a later phase: null rate and distinct counts were not collected',nullRate:'null rate',distinct:'distinct',values:'low-cardinality values (masked)',range:'range',samples:'common values (masked)',enumDist:'enum distribution',viewDetail:'Table Detail',viewEr:'Global ER Graph',erAllDomains:'All domains',erShowInfer:'Show inferred links',erEmpty:'No tables match the current domain filter',erHint:'Click any table card to open its detail view',sampleTitle:'Masked Value Preview',sampleNote:'Representative masked value matrix derived from column profiles with PII auto-masking (no raw rows)',fieldsCount:'{n} columns',missCount:'{n} without comment',issueCount:'{n} issues',noComment:'This table has no comment',relations:'Relations',noRel:'No relation to draw: no foreign key data and no shared key column',legendFk:'Solid: foreign key',legendView:'Solid: view dependency (parsed)',legendInfer:'Dashed: inferred from a shared column name (unconfirmed)',outer:'Outer ring: 2-hop neighbours',omitted:'{n} more relations not drawn',clickHint:'Click a node to open that table',downstream:'Downstream references',noDown:'No parsed view or SQL file references this table',kindView:'view',kindFile:'SQL file',kindRoutine:'routine',line:'line {n}',refCols:'Referenced columns',issues:'Issues',noIssues:'No recorded issues on the columns of this table',open:'Open',resolved:'Resolved',high:'high',medium:'medium',low:'low',involved:'Columns',notes:'Notes',noteRel:'Dashed relations are inferred only from a shared key-like column name and are not confirmed. Columns shared by more than 20 tables are skipped and at most 12 direct relations are drawn per table.',noteNoFk:'No foreign key data was provided, so solid lines come only from parsed view dependencies.',noteNoDs:'No view or SQL file was parsed, so there are no downstream references.',noteDs:'Downstream references cover parsed queries only. A column is attributed only when it is written with a table name or alias prefix; unqualified columns and SELECT * count at table level.',notePartial:'{n} non-query statements (such as INSERT … SELECT) only located tables through FROM and JOIN.',noteFail:'{n} sources could not be parsed and are not counted.',noteNoReg:'No registry was provided, so status and issues are not shown.',copyHead:'Table {name} ({kind})',copyComment:'Table comment: {text}',copyCols:'Columns:',copyRel:'Relations:',copyDown:'Downstream references:',copyInfer:'inferred',copySource:'source',noneText:'none',stats:'{t} tables · {v} views · {f} columns · {m} columns without comment · {mc} tables without comment · {i} recorded issues',generated:'Generated {time} · source {source}'}};
var K={same_name_different_meaning:['同名字段不同含义','Same column name, different meanings'],sql_parse_failure:['SQL 解析失败','SQL parse failure'],metric_conflict:['指标口径冲突','Metric conflict'],missing_table_comment:['缺表注释','Missing table comment'],missing_column_comment:['缺字段注释','Missing column comment'],duplicate_table_name:['表名重复','Duplicate table name'],cross_table_field_name:['跨表同名字段','Cross-table column name'],source_failure:['来源读取失败','Source failure']};
var L={zh:{brandHint:'单文件离线 · 本机生成',gapExport:'导出缺口清单',gapDone:'已导出缺口清单',gapName:'dbcanon-字段缺口.csv',all:'全部',miss_table:'缺表注释',miss_col:'缺字段注释',issue:'有问题',alert:'有告警',view:'视图',tables:'表',views:'视图',columns:'字段',issues:'问题'},en:{brandHint:'single file offline · generated locally',gapExport:'Export gap list',gapDone:'Gap list exported',gapName:'dbcanon-field-gaps.csv',all:'All',miss_table:'Missing table comment',miss_col:'Missing column comment',issue:'With issues',alert:'With alerts',view:'Views',tables:'Tables',views:'Views',columns:'Columns',issues:'Issues'}};
var FILTERS=['all','miss_table','miss_col','issue','alert','view'];
var lang='zh';
try{lang=localStorage.getItem('dbcanon-dict-lang')||data.lang||'zh'}catch(e){lang=data.lang||'zh'}
if(lang!=='en'){lang='zh'}
function t(k){return T[lang][k]||k}
function fmt(s,o){return s.replace(/\{(\w+)\}/g,function(m,k){return o[k]===undefined?m:o[k]})}
function esc(v){return String(v===null||v===undefined?'':v).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;')}
function kindLabel(k){return K[k]?K[k][lang==='zh'?0:1]:k}
function l(k){return L[lang][k]||k}
var ACCENTS=['emerald','sapphire','graphite','amber'];
var accent='emerald';
try{var ac=localStorage.getItem('dbcanon-dict-accent');if(ACCENTS.indexOf(ac)>=0){accent=ac}}catch(e){}
var audience='dev';
try{var au=localStorage.getItem('dbcanon-dict-audience');if(au==='biz'||au==='dev'){audience=au}}catch(e){}
function brandBar(){return '<div class="brandbar"><span class="brand-logo">'+data.bm+'</span><span class="brand-name">'+esc(data.bn)+'</span><span class="brand-version">v'+esc(data.bv)+'</span><span class="brand-hint">'+esc(l('brandHint'))+'</span></div>'}
var app=document.getElementById('app');
var theme=(window.matchMedia&&window.matchMedia('(prefers-color-scheme:dark)').matches)?'dark':'light';try{var st=localStorage.getItem('dbcanon-dict-theme');if(st==='dark'||st==='light'){theme=st}}catch(e){}
var state={q:'',sel:-1,match:[],filter:'all',colFilter:'all',colTarget:'',mode:'detail',erDomain:'all',erInfer:true,erZoom:1,audience:audience,cmdkOpen:false,cmdkQ:'',cmdkIdx:0,cmdkHits:[]};
var haystack=null;
function text(v){return v===null||v===undefined?'':String(v)}
function buildHaystack(){haystack=data.tables.map(function(tb){var parts=[tb.n,text(tb.c),text(tb.ly),text(tb.role),text(tb.grain),text(tb.sec),text(tb.owner),text(tb.dom)];tb.iss.forEach(function(idx){if(data.issues[idx]){parts.push(text(data.issues[idx].sub));parts.push(text(data.issues[idx].k))}});tb.cs.forEach(function(c){parts.push(c.n);parts.push(text(c.c));if(c.sec){parts.push(c.sec)}if(c.pii){parts.push('pii '+c.pii)}});return parts.join('\n').toLowerCase()})}
function fuzzyScore(hay,q){
 if(!q){return 1}
 var idx=hay.indexOf(q);
 if(idx>=0){return 100-Math.min(idx,60)}
 var pos=0,score=0,run=0;
 for(var i=0;i<q.length;i++){
  var found=hay.indexOf(q[i],pos);
  if(found<0){return 0}
  run=found===pos?run+2:1;
  score+=run;
  pos=found+1;
 }
 return Math.min(39,score);
}
function tableMissing(table){return !text(table.c).trim()}
function columnsMissing(table){return table.cs.some(function(c){return !text(c.c).trim()})}
function countFor(filter){
 var saved=state.filter;state.filter=filter;
 var total=data.tables.reduce(function(sum,_,i){return passFilter(i)?sum+1:sum},0);
 state.filter=saved;
 return total;
}
function chipLabel(f){var n=countFor(f);return l(f)+' '+n}
function passFilter(i){
 var tb=data.tables[i];
 if(state.filter==='miss_table'){return tableMissing(tb)}
 if(state.filter==='miss_col'){return columnsMissing(tb)}
 if(state.filter==='issue'){return tb.iss.length>0}
 if(state.filter==='alert'){return !!(tb.al&&tb.al.length)}
 if(state.filter==='view'){return tb.k==='view'}
 return true;
}
function searchScore(i,q){
 var tb=data.tables[i];
 var tn=tb.n.toLowerCase();
 var bare=tn.indexOf('.')>=0?tn.slice(tn.lastIndexOf('.')+1):tn;
 if(tn===q||bare===q){return 100}
 if(tn.indexOf(q)===0||bare.indexOf(q)===0){return 80}
 if(tb.cs.some(function(c){return c.n.toLowerCase()===q})){return 70}
 if(tn.indexOf(q)>=0){return 60}
 if(text(tb.dom).toLowerCase().indexOf(q)>=0||text(tb.owner).toLowerCase().indexOf(q)>=0){return 50}
 return haystack[i].indexOf(q)>=0?20:0;
}
function runSearch(){
 var q=state.q.trim().toLowerCase();
 if(!haystack){buildHaystack()}
 if(!q){
  state.match=data.tables.reduce(function(acc,_,i){return passFilter(i)?acc.concat(i):acc},[]);
  return;
 }
 var scored=[];
 data.tables.forEach(function(_,i){
  if(!passFilter(i)){return}
  var sc=searchScore(i,q);
  if(sc>0){scored.push([sc,i])}
 });
 scored.sort(function(a,b){return b[0]-a[0]||a[1]-b[1]});
 state.match=scored.map(function(x){return x[1]});
}
function srcLabel(code){if(code==='human'){return t('srcHuman')}if(code==='ai'){return t('srcAi')}return t('srcDb')}
function statusLabel(code){if(!code){return ''}return t(code)}
function badge(code){var cls=code==='confirmed'?'ok':(code==='conflict'?'bad':(code==='pending'||code==='inferred'?'warn':'info'));return '<span class="badge '+cls+'">'+esc(statusLabel(code))+'</span>'}
function isHit(col,q){return !!q&&(col.n.toLowerCase().indexOf(q)>=0||text(col.c).toLowerCase().indexOf(q)>=0)}
function sideItem(tb,i){
 var issues=tb.iss.length;
 return '<button type="button" class="side-item'+(i===state.sel?' on':'')+(issues?' has-issue':'')+'" data-i="'+i+'"><span class="side-name">'+esc(tb.n)+'</span><span class="side-meta">'+esc(t(tb.k))+' · '+esc(fmt(t('fieldsCount'),{n:tb.cs.length}))+(issues?' · '+esc(fmt(t('issueCount'),{n:issues})):'')+'</span></button>';
}
function renderSide(){
 var list=document.getElementById('side-list');
 var q=state.q.trim().toLowerCase();
 var shown=state.match.slice(0,1500);
 var html=shown.map(function(i){return sideItem(data.tables[i],i)}).join('');
 if(!state.match.length){html='<p class="empty">'+esc(t('noMatch'))+'</p>'}
 else if(state.match.length>shown.length){html+='<p class="side-more">'+esc(fmt(t('more'),{n:state.match.length-shown.length}))+'</p>'}
 list.innerHTML=html;
}
function profileCell(col,q){
 var hit=isHit(col,q)?' hit':'';
 if(!col.p){return '<td class="muted'+hit+'">'+esc(t('none'))+'</td>'}
 var p=col.p;
 var out='<td'+hit+'>';
 if(p.nr!==null&&p.nr!==undefined){var pct=Math.round(p.nr*100);out+='<span class="pbar"><i style="width:'+pct+'%"></i></span> <span class="muted">'+esc(t('nullRate'))+' '+pct+'%</span>'}
 if(p.dc!==null&&p.dc!==undefined){out+='<div class="muted">'+esc(t('distinct'))+' '+esc(p.dc)+'</div>'}
 if(p.min&&p.max){out+='<div class="prange"><span class="muted">'+esc(t('range'))+'</span> <code>'+esc(p.min)+' .. '+esc(p.max)+'</code></div>'}
 if(p.ec&&p.ec.length){var total=p.ec.reduce(function(sum,item){return sum+(item.c||0)},0);out+='<div class="pdist" title="'+esc(t('enumDist'))+'">'+p.ec.slice(0,6).map(function(item){var share=total>0?Math.round((item.c/total)*100):0;return '<div class="pdist-row"><span class="pdist-val" title="'+esc(item.v)+'">'+esc(item.v)+'</span><span class="pdist-track"><i class="pdist-fill" style="width:'+share+'%"></i></span><span class="pdist-pct">'+share+'%</span></div>'}).join('')+'</div>'}
 else if(p.ev&&p.ev.length){out+='<div class="chips" title="'+esc(t('values'))+'">'+p.ev.map(function(v){return '<span class="chip">'+esc(v)+'</span>'}).join('')+'</div>'}
 else if(p.mv&&p.mv.length){out+='<div class="chips" title="'+esc(t('samples'))+'">'+p.mv.map(function(v){return '<span class="chip sample">'+esc(v)+'</span>'}).join('')+'</div>'}
 return out+'</td>';
}
function isTimeCol(col){
 var n=col.n.toLowerCase(),ty=text(col.t).toLowerCase();
 return ty.indexOf('date')>=0||ty.indexOf('time')>=0||n.indexOf('_at')>0||n.indexOf('date')>=0||n.indexOf('time')>=0;
}
function passColFilter(col,cf){
 if(cf==='keys'){return !!(col.pk||col.uq||col.n.toLowerCase().slice(-3)==='_id')}
 if(cf==='time'){return isTimeCol(col)}
 if(cf==='pii'){return !!(col.pii||col.sec==='L3'||col.sec==='L4')}
 if(cf==='miss'){return !text(col.c).trim()}
 if(cf==='alert'){return !!(col.al&&col.al.length)}
 return true;
}
function columnsPanel(tb,q){
 var isBiz=state.audience==='biz';
 var cfs=[['all','cfAll'],['keys','cfKeys'],['time','cfTime'],['pii','cfPii'],['miss','cfMiss'],['alert','cfAlert']];
 var colBar='<div class="col-filters">'+cfs.map(function(pair){var cnt=tb.cs.filter(function(c){return passColFilter(c,pair[0])}).length;return '<button type="button" class="col-filter'+(state.colFilter===pair[0]?' on':'')+'" data-cf="'+pair[0]+'">'+esc(t(pair[1]))+' '+cnt+'</button>'}).join('')+'</div>';
 var visible=tb.cs.filter(function(c){return passColFilter(c,state.colFilter)});
 var profileHead=tb.pp?'':'<th>'+esc(t('profile'))+'</th>';
 var techHead=isBiz?'':'<th>'+esc(t('type'))+'</th><th>'+esc(t('nullable'))+'</th><th>'+esc(t('key'))+'</th>';
 var head='<table class="cols"><thead><tr><th>'+esc(t('fields'))+'</th>'+techHead+'<th>'+esc(t('comment'))+'</th><th>'+esc(t('source'))+'</th><th>'+esc(t('status'))+'</th>'+profileHead+'</tr></thead><tbody>';
 var rows=visible.map(function(col){
  var hit=isHit(col,q)?' hit':'';
  var isTgt=state.colTarget&&col.n.toLowerCase()===state.colTarget;
  var rCls=(hit+(isTgt?' col-target':'')+(col.sec==='L4'?' row-sec-l4':(col.sec==='L3'?' row-sec-l3':(col.pii?' row-pii':'')))).trim();
  var comment=text(col.c).trim()?esc(col.c):'<span class="miss">'+esc(t('miss'))+'</span>';
  var keys=[];if(col.pk){keys.push(t('pk'))}if(col.uq){keys.push(t('uq'))}
  var techCells=isBiz?'':'<td class="mono muted">'+esc(col.t)+'</td><td class="muted">'+esc(col.nu?t('yes'):t('no'))+'</td><td class="muted">'+esc(keys.join(' / ')||t('none'))+'</td>';
  var govTags='';if(col.sec&&(col.sec==='L3'||col.sec==='L4')){govTags+='<span class="badge sec-'+esc(col.sec.toLowerCase())+'" title="'+esc(col.sec==='L4'?'L4':'L3')+'">'+esc(col.sec)+'</span>'}if(col.pii){govTags+='<span class="badge pii" title="PII">PII'+(col.mask?' · '+esc(col.mask):'')+'</span>'}if(col.al&&col.al.length){govTags+=col.al.slice(0,2).map(alertPill).join('')}var colHash='#'+encodeURIComponent(tb.n)+'/'+encodeURIComponent(col.n);return '<tr id="col-'+esc(col.n.toLowerCase())+'" class="'+rCls+'"><td class="mono"><span>'+esc(col.n)+'</span> <button type="button" class="col-link-btn" data-copy-link="'+esc(colHash)+'" title="'+esc(t('copyColLink'))+'">#</button>'+(govTags?'<div class="col-gov">'+govTags+'</div>':'')+'</td>'+techCells+'<td>'+comment+'</td><td class="src">'+esc(text(col.c).trim()?srcLabel(col.src):t('none'))+'</td><td>'+(col.st?badge(col.st):'<span class="muted">'+esc(t('unassigned'))+'</span>')+(col.cp?'<div class="muted">→ '+esc(col.cp)+'</div>':'')+'</td>'+(tb.pp?'':profileCell(col,q))+'</tr>';
 }).join('');
 var note=tb.pp?'<small>'+esc(t('profilePending'))+'</small>':'<small>'+esc(t('profileDone'))+'</small>';
 return '<section class="panel"><h2>'+esc(t('fields'))+' <small>'+esc(fmt(t('fieldsCount'),{n:visible.length}))+'</small>'+note+'</h2>'+colBar+'<div class="scroll">'+head+rows+'</tbody></table></div></section>';
}
function lineagePanel(tb,index){
 var ups=(tb.up||[]).slice(0,6);
 var dns=(tb.dn||[]).slice(0,6);
 if(!ups.length&&!dns.length){return '<section class="panel"><h2>'+esc(t('lineageTitle'))+'</h2><div class="body"><p class="empty">'+esc(t('lineageNone'))+'</p></div></section>'}
 var rows=Math.max(ups.length,dns.length,1);
 var W=680,H=Math.max(110,rows*42+36),cy=H/2;
 var cx=W/2,ux=110,dx=W-110,bw=160,bh=28;
 var svg='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(t('lineageTitle'))+'">';
 ups.forEach(function(ti,i){
  var y=(H/(ups.length+1))*(i+1);
  var ut=data.tables[ti];
  var utip=t('lineageUp')+' · '+ut.n+(text(ut.c).trim()?' · '+text(ut.c).trim():'')+' · '+t('lineageJump');
  svg+='<path class="edge lin" d="M '+(ux+bw/2)+' '+y+' C '+((ux+bw/2+cx-bw/2)/2)+' '+y+' '+((ux+bw/2+cx-bw/2)/2)+' '+cy+' '+(cx-bw/2)+' '+cy+'"/>';
  svg+='<g class="node up" data-i="'+ti+'" aria-label="'+esc(utip)+'"><title>'+esc(utip)+'</title><rect x="'+(ux-bw/2)+'" y="'+(y-bh/2)+'" width="'+bw+'" height="'+bh+'" rx="7"/><text x="'+ux+'" y="'+(y+4)+'" text-anchor="middle">'+esc(short(ut.n))+'</text></g>';
 });
 dns.forEach(function(ti,i){
  var y=(H/(dns.length+1))*(i+1);
  var dt=data.tables[ti];
  var dtip=t('lineageDown')+' · '+dt.n+(text(dt.c).trim()?' · '+text(dt.c).trim():'')+' · '+t('lineageJump');
  svg+='<path class="edge lin" d="M '+(cx+bw/2)+' '+cy+' C '+((cx+bw/2+dx-bw/2)/2)+' '+cy+' '+((cx+bw/2+dx-bw/2)/2)+' '+y+' '+(dx-bw/2)+' '+y+'"/>';
  svg+='<g class="node dn" data-i="'+ti+'" aria-label="'+esc(dtip)+'"><title>'+esc(dtip)+'</title><rect x="'+(dx-bw/2)+'" y="'+(y-bh/2)+'" width="'+bw+'" height="'+bh+'" rx="7"/><text x="'+dx+'" y="'+(y+4)+'" text-anchor="middle">'+esc(short(dt.n))+'</text></g>';
 });
 var ctip=tb.n+(text(tb.c).trim()?' · '+text(tb.c).trim():'');
 svg+='<g class="node center" data-i="'+index+'" aria-label="'+esc(ctip)+'"><title>'+esc(ctip)+'</title><rect x="'+(cx-bw/2)+'" y="'+(cy-bh/2)+'" width="'+bw+'" height="'+bh+'" rx="7"/><text x="'+cx+'" y="'+(cy+4)+'" text-anchor="middle">'+esc(short(tb.n))+'</text></g></svg>';
 return '<section class="panel"><h2>'+esc(t('lineageTitle'))+' <small>'+esc(t('lineageUp'))+' '+ups.length+' · '+esc(t('lineageDown'))+' '+dns.length+' · '+esc(t('lineageJump'))+'</small></h2><div class="body"><div class="mini-lineage">'+svg+'</div></div></section>';
}
function short(name){return name.length>22?name.slice(0,21)+'…':name}
function graphPanel(tb,index){
 if(!tb.rel.length){return '<section class="panel"><h2>'+esc(t('relations'))+'</h2><div class="body"><p class="empty">'+esc(t('noRel'))+'</p></div></section>'}
 var hubs=tb.rel.slice(0,12);
 var seen={};seen[index]=1;hubs.forEach(function(r){seen[r.to]=1});
 var outer=[];
 hubs.forEach(function(r){data.tables[r.to].rel.forEach(function(r2){if(!seen[r2.to]){seen[r2.to]=1;outer.push([r.to,r2.to])}})});
 outer=outer.slice(0,18);
 var W=720,H=430,cx=W/2,cy=H/2,r1=128,r2=205;
 var pos={};pos[index]=[cx,cy];
 hubs.forEach(function(r,i){var a=-Math.PI/2+i*2*Math.PI/hubs.length;pos[r.to]=[cx+r1*Math.cos(a),cy+r1*Math.sin(a)]});
 outer.forEach(function(pair,i){var a=-Math.PI/2+i*2*Math.PI/outer.length;pos[pair[1]]=[cx+r2*Math.cos(a),cy+r2*Math.sin(a)]});
 var svg='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(t('relations'))+'">';
 outer.forEach(function(pair){var a=pos[pair[0]],b=pos[pair[1]];svg+='<line class="edge" x1="'+a[0]+'" y1="'+a[1]+'" x2="'+b[0]+'" y2="'+b[1]+'"/>'});
 hubs.forEach(function(r){var b=pos[r.to];var cls=r.kind==='foreign_key'?'fk':(r.kind==='view_dependency'?'view':'infer');svg+='<line class="edge '+cls+'" x1="'+cx+'" y1="'+cy+'" x2="'+b[0]+'" y2="'+b[1]+'"/>';
  if(r.kind==='same_name'){var mx=(cx+b[0])/2,my=(cy+b[1])/2;svg+='<text class="elabel" x="'+mx+'" y="'+(my-4)+'" text-anchor="middle">'+esc(short(r.column))+(r.shared>1?' +'+(r.shared-1):'')+'</text>'}});
 function node(i,cls){var p=pos[i];return '<g class="node '+cls+'" data-i="'+i+'"><rect x="'+(p[0]-52)+'" y="'+(p[1]-13)+'" width="104" height="26" rx="6"/><text x="'+p[0]+'" y="'+(p[1]+4)+'" text-anchor="middle">'+esc(short(data.tables[i].n))+'</text></g>'}
 hubs.forEach(function(r){svg+=node(r.to,'hub')});
 outer.forEach(function(pair){svg+=node(pair[1],'outer')});
 svg+=node(index,'center')+'</svg>';
 var legend='<div class="legend"><span><i class="fk"></i>'+esc(t('legendView'))+'</span><span><i class="dash"></i>'+esc(t('legendInfer'))+'</span>'+(outer.length?'<span>'+esc(t('outer'))+'</span>':'')+'<span>'+esc(t('clickHint'))+'</span></div>';
 if(data.flags.fk){legend='<div class="legend"><span><i></i>'+esc(t('legendFk'))+'</span><span><i></i>'+esc(t('legendView'))+'</span><span><i class="dash"></i>'+esc(t('legendInfer'))+'</span>'+(outer.length?'<span>'+esc(t('outer'))+'</span>':'')+'<span>'+esc(t('clickHint'))+'</span></div>'}
 var omitted=tb.omitted?'<small>'+esc(fmt(t('omitted'),{n:tb.omitted}))+'</small>':'';
 return '<section class="panel"><h2>'+esc(t('relations'))+' '+omitted+'</h2><div class="body">'+legend+'<div class="graph">'+svg+'</div></div></section>';
}
function downstreamPanel(tb){
 if(!data.flags.ds){return ''}
 var body;
 if(!tb.down.length){body='<p class="empty">'+esc(t('noDown'))+'</p>'}
 else{
  body='<div class="uses">'+tb.down.map(function(u){
   var kind=u.k==='view'?t('kindView'):(u.k==='sql_file'?t('kindFile'):t('kindRoutine'));
   var where=u.k==='sql_file'?esc(u.c)+(u.f?'<span class="where">（'+esc(u.f)+'）</span>':''):esc(u.c);
   return '<div class="use"><span class="badge info">'+esc(kind)+'</span><span class="mono">'+where+'</span><span class="where">'+esc(fmt(t('line'),{n:u.l}))+'</span></div>';
  }).join('')+'</div>';
  if(tb.dcols.length){body+='<h3 class="meta">'+esc(t('refCols'))+'</h3><div class="uses">'+tb.dcols.map(function(c){return '<div class="use"><span class="mono">'+esc(c.column)+'</span><span class="where">'+c.uses.map(function(i){return esc(tb.down[i].c)+' '+esc(fmt(t('line'),{n:tb.down[i].l}))}).join(' · ')+'</span></div>'}).join('')+'</div>'}
 }
 return '<section class="panel"><h2>'+esc(t('downstream'))+' <small>'+esc(tb.down.length)+'</small></h2><div class="body">'+body+'</div></section>';
}
function issuesPanel(tb){
 if(!data.flags.reg){return ''}
 var body;
 if(!tb.iss.length){body='<p class="empty">'+esc(t('noIssues'))+'</p>'}
 else{
  body='<div class="issues">'+tb.iss.map(function(i){var issue=data.issues[i];
   var cls=issue.sev==='high'?'bad':(issue.sev==='medium'?'warn':'info');
   var involved=tb.cs.filter(function(c){return c.iss.indexOf(i)>=0}).map(function(c){return c.n});
   var stateText=issue.res?'<span class="badge ok">'+esc(t('resolved'))+'</span>':'<span class="badge warn">'+esc(t('open'))+'</span>';
   return '<div class="issue"><span class="badge '+cls+'">'+esc(t(issue.sev==='high'?'high':(issue.sev==='medium'?'medium':'low')))+'</span><span class="badge">'+esc(kindLabel(issue.k))+'</span>'+stateText+'<span class="where">'+esc(issue.sub)+'</span>'+(issue.res?'<span class="where">'+esc(issue.res)+'</span>':'')+'<span class="where">'+esc(t('involved'))+'：'+involved.map(esc).join('、')+'</span></div>';
  }).join('')+'</div>';
 }
 return '<section class="panel"><h2>'+esc(t('issues'))+' <small>'+esc(tb.iss.length)+'</small></h2><div class="body">'+body+'</div></section>';
}
function notesPanel(){
 var notes=['<li>'+esc(t('noteRel'))+'</li>'];
 if(!data.flags.fk){notes.push('<li>'+esc(t('noteNoFk'))+'</li>')}
 if(!data.flags.ds){notes.push('<li>'+esc(t('noteNoDs'))+'</li>')}
 else{notes.push('<li>'+esc(t('noteDs'))+'</li>');
  if(data.flags.part){notes.push('<li>'+esc(fmt(t('notePartial'),{n:data.flags.part}))+'</li>')}
  if(data.flags.fail){notes.push('<li>'+esc(fmt(t('noteFail'),{n:data.flags.fail}))+'</li>')}}
 if(!data.flags.reg){notes.push('<li>'+esc(t('noteNoReg'))+'</li>')}
 return '<section class="panel"><h2>'+esc(t('notes'))+'</h2><div class="body"><ul class="notes">'+notes.join('')+'</ul></div></section>';
}
function sampleValuesFor(col){
 if(!col.p){return []}
 var p=col.p;
 if(p.ec&&p.ec.length){return p.ec.slice(0,3).map(function(x){return x.v})}
 if(p.ev&&p.ev.length){return p.ev.slice(0,3)}
 if(p.mv&&p.mv.length){return p.mv.slice(0,3)}
 if(p.min&&p.max){return [p.min,p.max]}
 return [];
}
function samplePanel(tb){
 var cols=tb.cs.filter(function(c){return sampleValuesFor(c).length>0});
 if(!cols.length){return ''}
 var shown=cols.slice(0,10);
 var rows=[0,1,2].map(function(r){
  var cells=shown.map(function(c){var vals=sampleValuesFor(c);return '<td class="mono">'+(vals[r]!==undefined?esc(vals[r]):'<span class="muted">—</span>')+'</td>'}).join('');
  return '<tr><td class="muted mono">#'+(r+1)+'</td>'+cells+'</tr>';
 }).join('');
 var head='<tr><th>#</th>'+shown.map(function(c){return '<th class="mono">'+esc(c.n)+'</th>'}).join('')+'</tr>';
 return '<section class="panel"><h2>'+esc(t('sampleTitle'))+' <small>'+esc(t('sampleNote'))+'</small></h2><div class="scroll"><table class="cols sample-tbl"><thead>'+head+'</thead><tbody>'+rows+'</tbody></table></div></section>';
}
function tableDomain(name){
 var bare=String(name||'').split('.').pop();
 var idx=bare.indexOf('_');
 return idx>0&&idx<bare.length-1?bare.slice(0,idx).toLowerCase():'default';
}
function renderErView(){
 var host=document.getElementById('detail');
 var counts={};
 data.tables.forEach(function(tb){var d=tableDomain(tb.n);counts[d]=(counts[d]||0)+1});
 var domains=Object.keys(counts).sort();
 var idxs=[];
 for(var i=0;i<data.tables.length;i++){
  if(state.erDomain==='all'||tableDomain(data.tables[i].n)===state.erDomain){idxs.push(i)}
 }
 var toolbar='<div class="er-toolbar"><div class="er-domains"><button type="button" class="filter'+(state.erDomain==='all'?' on':'')+'" data-erd="all">'+esc(t('erAllDomains'))+' ('+data.tables.length+')</button>'
  +domains.map(function(d){return '<button type="button" class="filter'+(state.erDomain===d?' on':'')+'" data-erd="'+esc(d)+'">'+esc(d)+' ('+counts[d]+')</button>'}).join('')
  +'</div><div class="er-controls"><label class="er-check"><input type="checkbox" id="er-infer"'+(state.erInfer?' checked':'')+'> '+esc(t('erShowInfer'))+'</label>'
  +'<button type="button" class="filter" data-erz="out">−</button><span class="mono muted">'+Math.round(state.erZoom*100)+'%</span><button type="button" class="filter" data-erz="in">+</button><button type="button" class="filter" data-erz="reset">100%</button></div></div>';
 if(!idxs.length){host.innerHTML=toolbar+'<p class="empty">'+esc(t('erEmpty'))+'</p>';return}
 var shown=idxs.slice(0,48);
 var colsPerRow=Math.max(2,Math.min(5,Math.ceil(Math.sqrt(shown.length))));
 var cardW=196,cardH=78,gapX=48,gapY=42,pad=28;
 var pos={};
 shown.forEach(function(ti,k){
  var col=k%colsPerRow,row=Math.floor(k/colsPerRow);
  pos[ti]={x:pad+col*(cardW+gapX),y:pad+row*(cardH+gapY)};
 });
 var rowsCount=Math.ceil(shown.length/colsPerRow);
 var svgW=pad*2+colsPerRow*cardW+(colsPerRow-1)*gapX;
 var svgH=pad*2+rowsCount*cardH+(rowsCount-1)*gapY;
 var edgeSeen={},edgesSvg=[];
 shown.forEach(function(ti){
  var tb=data.tables[ti];
  tb.rel.forEach(function(r){
   if(!pos[r.to]){return}
   if(r.kind==='same_name'&&!state.erInfer){return}
   var key=Math.min(ti,r.to)+':'+Math.max(ti,r.to)+':'+r.kind;
   if(edgeSeen[key]){return}
   edgeSeen[key]=1;
   var a=pos[ti],b=pos[r.to];
   var x1=a.x+cardW/2,y1=a.y+cardH/2,x2=b.x+cardW/2,y2=b.y+cardH/2;
   var mx=(x1+x2)/2,my=(y1+y2)/2-18;
   var cls=r.kind==='foreign_key'?'er-edge fk':(r.kind==='view_dependency'?'er-edge view':'er-edge infer');
   edgesSvg.push('<path class="'+cls+'" d="M '+x1+' '+y1+' Q '+mx+' '+my+' '+x2+' '+y2+'" />');
  });
 });
 var nodesSvg=shown.map(function(ti){
  var tb=data.tables[ti],p=pos[ti];
  var pks=tb.cs.filter(function(c){return c.pk}).map(function(c){return c.n}).slice(0,2).join(', ');
  var sub=fmt(t('fieldsCount'),{n:tb.cs.length})+(pks?' · PK: '+pks:'');
  var cls='er-node'+(ti===state.sel?' active':'');
  return '<g class="'+cls+' node" data-i="'+ti+'" transform="translate('+p.x+','+p.y+')">'
   +'<rect width="'+cardW+'" height="'+cardH+'" rx="10" />'
   +'<text x="12" y="25" class="er-title">'+esc(short(tb.n))+'</text>'
   +'<text x="12" y="45" class="er-sub">'+esc(short(sub))+'</text>'
   +'<text x="12" y="63" class="er-dom">'+esc(tableDomain(tb.n))+' · '+esc(t(tb.k))+'</text></g>';
 }).join('');
 host.innerHTML=toolbar+'<div class="er-wrap"><div class="er-legend"><span><i class="dot fk"></i>'+esc(t('legendFk'))+'</span><span><i class="dot view"></i>'+esc(t('legendView'))+'</span><span><i class="dot infer"></i>'+esc(t('legendInfer'))+'</span><span class="muted">'+esc(t('erHint'))+'</span></div>'
  +'<div class="er-canvas"><svg viewBox="0 0 '+svgW+' '+svgH+'" width="'+Math.round(svgW*state.erZoom)+'" height="'+Math.round(svgH*state.erZoom)+'">'+edgesSvg.join('')+nodesSvg+'</svg></div></div>';
}
function renderDetail(){
 if(state.mode==='er'){renderErView();return}
 var host=document.getElementById('detail');
 if(state.sel<0){host.innerHTML='<p class="empty">'+esc(t('noMatch'))+'</p>';return}
 var tb=data.tables[state.sel];
 var isBiz=state.audience==='biz';
 var q=state.q.trim().toLowerCase();
 var badges='<span class="badge view">'+esc(t(tb.k))+'</span>'+(tb.ly?'<span class="badge">'+esc(tb.ly)+'</span>':'')+(tb.tmp?'<span class="badge tmp">'+esc(t('tmp'))+'</span>':'')+'<span class="badge">'+esc(fmt(t('fieldsCount'),{n:tb.cs.length}))+'</span>'+(tb.sec?'<span class="badge sec-'+esc(tb.sec.toLowerCase())+'" title="'+esc(tb.sec)+'">'+esc(tb.sec)+'</span>':'')+(tb.dom?'<span class="badge">'+esc(tb.dom)+'</span>':'')+(tb.owner?'<span class="badge">@'+esc(tb.owner)+'</span>':'');
 var missing=tb.cs.filter(function(c){return !text(c.c).trim()}).length;
 if(missing){badges+='<span class="badge warn">'+esc(fmt(t('missCount'),{n:missing}))+'</span>'}
 if(tb.iss.length){badges+='<span class="badge bad">'+esc(fmt(t('issueCount'),{n:tb.iss.length}))+'</span>'}
 var ddlBtn=isBiz?'':'<button type="button" class="copy ghost" id="copy-ddl">'+esc(t('copyDdl'))+'</button>';
 host.innerHTML='<div class="thead"><h2 class="tname">'+esc(tb.n)+'</h2><div class="badges">'+badges+'</div><div class="tactions">'+ddlBtn+'<button type="button" class="copy" id="copy">'+esc(t('copy'))+'</button></div></div>'
  +'<p class="comment">'+(text(tb.c).trim()?esc(tb.c):'<span class="miss">'+esc(t('noComment'))+'</span>')+'</p>'
  +insightBanner(tb)+lineagePanel(tb,state.sel)+columnsPanel(tb,q)+(isBiz?'':sqlPanel(tb))+samplePanel(tb)+graphPanel(tb,state.sel)+downstreamPanel(tb)+issuesPanel(tb)+notesPanel();
 if(state.colTarget){var tgtEl=document.getElementById('col-'+state.colTarget);if(tgtEl&&tgtEl.scrollIntoView){tgtEl.scrollIntoView({block:'center'})}}
}
function copyText(){
 var tb=data.tables[state.sel];
 var lines=[fmt(t('copyHead'),{name:tb.n,kind:t(tb.k)}),fmt(t('copyComment'),{text:text(tb.c).trim()||t('noneText')}),t('copyCols')];
 tb.cs.forEach(function(c){var parts=['- '+tb.n+'.'+c.n+' '+c.t+(c.nu?'':' '+t('no')+t('nullable'))];if(c.pk){parts.push(t('pk'))}
  parts.push(text(c.c).trim()?c.c:'['+t('miss')+']');
  if(text(c.c).trim()){parts.push('('+t('copySource')+': '+srcLabel(c.src)+')')}
  if(c.st){parts.push('['+statusLabel(c.st)+(c.cp?' · '+c.cp:'')+']')}
  if(c.sec||c.pii){parts.push('['+[c.sec,c.pii?'PII('+c.pii+')':'',c.mask?'mask='+c.mask:''].filter(Boolean).join(' · ')+']')}
  if(c.p){
   if(c.p.ec&&c.p.ec.length){var tot=c.p.ec.reduce(function(s,x){return s+(x.c||0)},0);parts.push('enum=['+c.p.ec.slice(0,8).map(function(x){return x.v+(tot>0?'('+Math.round((x.c/tot)*100)+'%)':'')}).join(', ')+']')}
   else if(c.p.ev&&c.p.ev.length){parts.push('enum=['+c.p.ev.join(', ')+']')}
   else if(c.p.mv&&c.p.mv.length){parts.push('samples=['+c.p.mv.join(', ')+']')}
   if(c.p.min&&c.p.max){parts.push('range='+c.p.min+'..'+c.p.max)}
  }
  lines.push(parts.join(' | '))});
 var rel=tb.rel.map(function(r){var other=data.tables[r.to].n;return other+' ('+(r.kind==='same_name'?t('copyInfer')+' · '+r.column:r.kind==='foreign_key'?'FK · '+r.column:t('kindView'))+')'});
 if(rel.length){lines.push(t('copyRel'));lines=lines.concat(rel.map(function(x){return '- '+x}))}
 if(data.flags.ds){lines.push(t('copyDown'));lines=lines.concat(tb.down.length?tb.down.map(function(u){return '- '+u.c+(u.f?' ('+u.f+')':'')+' '+fmt(t('line'),{n:u.l})}):[t('noneText')])}
 return lines.join('\n');
}
function copyDdlText(){
 var tb=data.tables[state.sel];
 var lines=[];
 if(text(tb.c).trim()){lines.push('-- '+tb.n+': '+text(tb.c).trim())}
 lines.push((tb.k==='view'?'-- VIEW ':'CREATE TABLE ')+tb.n+' (');
 tb.cs.forEach(function(c,idx){
  var decl='  '+c.n+' '+c.t+(c.nu?'':' NOT NULL')+(c.pk?' PRIMARY KEY':(c.uq?' UNIQUE':''));
  var comma=idx+1<tb.cs.length?',':'';
  var notes=[];
  if(text(c.c).trim()){notes.push(text(c.c).trim())}
  if(c.p){
   if(c.p.ec&&c.p.ec.length){var tot=c.p.ec.reduce(function(s,x){return s+(x.c||0)},0);notes.push('enum=['+c.p.ec.slice(0,6).map(function(x){return x.v+(tot>0?'('+Math.round((x.c/tot)*100)+'%)':'')}).join(', ')+']')}
   if(c.p.min&&c.p.max){notes.push('range='+c.p.min+'..'+c.p.max)}
  }
  lines.push((tb.k==='view'?'-- ':'')+decl+comma+(notes.length?' -- '+notes.join(' | '):''));
 });
 lines.push(tb.k==='view'?'-- );':');');
 return lines.join('\n');
}
function copyRawText(value,onDone){
 if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(value).then(function(){onDone(true)},function(){fallbackRaw()});return}
 fallbackRaw();
 function fallbackRaw(){var area=document.createElement('textarea');area.value=value;area.style.position='fixed';area.style.opacity='0';document.body.appendChild(area);area.select();var ok=false;try{ok=document.execCommand('copy')}catch(err){ok=false}document.body.removeChild(area);onDone(ok)}
}
function writeClipboard(value,btnId,labelKey,baseCls){
 var button=document.getElementById(btnId);
 function done(ok){button.textContent=t(ok?'copied':'copyFailed');button.className=baseCls+(ok?' done':'');setTimeout(function(){button.textContent=t(labelKey);button.className=baseCls},1800)}
 if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(value).then(function(){done(true)},function(){fallback()});return}
 fallback();
 function fallback(){var area=document.createElement('textarea');area.value=value;area.style.position='fixed';area.style.opacity='0';document.body.appendChild(area);area.select();var ok=false;try{ok=document.execCommand('copy')}catch(e){ok=false}document.body.removeChild(area);done(ok)}
}
function copyForAI(){writeClipboard(copyText(),'copy','copy','copy')}
function alertPill(a){
 var cls=a.s==='high'?'alert-high':(a.s==='medium'?'alert-med':'alert-info');
 return '<span class="alert-pill '+cls+'" title="'+esc(a.d)+'">'+esc(a.c)+'</span>';
}
function insightBanner(tb){
 var parts=[];
 if(tb.role){parts.push('<span><strong>'+esc(t('roleLabel'))+':</strong> <span class="badge info">'+esc(tb.role)+'</span></span>')}
 if(tb.grain){parts.push('<span><strong>'+esc(t('grainLabel'))+':</strong> <span class="mono">'+esc(tb.grain)+'</span></span>')}
 if(tb.fh){
  var f=[];
  if(tb.fh.sd&&tb.fh.sd.length){f.push('WHERE '+tb.fh.sd[0])}
  if(tb.fh.tm&&tb.fh.tm.length){f.push('time:'+tb.fh.tm[0])}
  if(tb.fh.tn&&tb.fh.tn.length){f.push('tenant:'+tb.fh.tn[0])}
  if(f.length){parts.push('<span><strong>'+esc(t('filterLabel'))+':</strong> <span class="mono">'+esc(f.join(' · '))+'</span></span>')}
 }
 if(tb.al&&tb.al.length){parts.push('<span><strong>'+esc(t('alertLabel'))+':</strong> '+tb.al.slice(0,4).map(alertPill).join(' ')+'</span>')}
 return parts.length?'<div class="insight-bar">'+parts.join('')+'</div>':'';
}
function sqlPanel(tb){
 if(!tb.sq||!tb.sq.pv){return ''}
 var blocks='<pre class="sql-block"><code>'+esc(tb.sq.pv)+'</code></pre>';
 if(tb.sq.kp){blocks+='<h3 class="meta">'+esc(t('sqlKpi'))+'</h3><pre class="sql-block"><code>'+esc(tb.sq.kp)+'</code></pre>'}
 if(tb.sq.jn){blocks+='<h3 class="meta">'+esc(t('sqlJoin'))+'</h3><pre class="sql-block"><code>'+esc(tb.sq.jn)+'</code></pre>'}
 return '<section class="panel"><h2>'+esc(t('sqlTitle'))+' <small>'+esc(t('sqlPreview'))+'</small></h2><div class="body">'+blocks+'</div></section>';
}
function copyDdl(){writeClipboard(copyDdlText(),'copy-ddl','copyDdl','copy ghost')}



function csvCell(value){
 var textValue=text(value).replace(/\r?\n/g,' ');
 if(/[",]/.test(textValue)){return '"'+textValue.replace(/"/g,'""')+'"'}
 return textValue;
}
function gapCsv(){
 var rows=[['对象类型','表','字段','类型','可空','注释来源','问题数']];
 data.tables.forEach(function(tb){
  if(tableMissing(tb)){rows.push(['表',tb.n,'','','','',String(tb.iss.length)])}
  tb.cs.forEach(function(col){
   if(text(col.c).trim()){return}
   var source=col.src?srcLabel(col.src):'';
   rows.push(['字段',tb.n,col.n,col.t,col.nu?t('yes'):t('no'),source,String(col.iss.length)]);
  });
 });
 return rows.map(function(row){return row.map(csvCell).join(',')}).join('\r\n')+'\r\n';
}
function exportGaps(){
 var rows=gapCsv();
 if(rows.split('\r\n').length<=2){return false}
 var blob=new Blob(['\uFEFF'+rows],{type:'text/csv;charset=utf-8'});
 var url=URL.createObjectURL(blob);
 var link=document.createElement('a');
 link.href=url;link.download=l('gapName');
 document.body.appendChild(link);link.click();document.body.removeChild(link);
 setTimeout(function(){URL.revokeObjectURL(url)},4000);
 return true;
}
function kpiHtml(){
 var c=data.counts;
 var missingTables=c.mc+(c.mcv||0);
 var items=[
  {k:'tables',v:c.t,f:'',tone:''},
  {k:'views',v:c.v,f:'',tone:''},
  {k:'columns',v:c.f,f:'',tone:''},
  {k:'miss_table',v:missingTables,f:'miss_table',tone:missingTables?'warn':''},
  {k:'miss_col',v:c.m,f:'miss_col',tone:c.m?'warn':''},
  {k:'issue',v:c.i,f:'issue',tone:c.i?'bad':''}
 ];
 return items.map(function(it){
  var label=it.k==='issue'?l('issues'):l(it.k);
  return '<button type="button" class="kpi '+it.tone+(it.f&&state.filter===it.f?' on':'')+'"'+(it.f?' data-f="'+it.f+'"':' disabled')+'><span class="kpi-v">'+esc(it.v)+'</span><span class="kpi-k">'+esc(label)+'</span>'+ (it.k==='miss_table'&&c.mcv?'<span class="kpi-sub">'+esc(l('tables')+' '+(c.mc||0)+' · '+l('views')+' '+c.mcv)+'</span>':'') +'</button>';
 }).join('');
}
function toastLike(message){
 var host=document.getElementById('toast');
 if(!host){return}
 host.textContent=message;host.className='toast on';
 clearTimeout(toastLike.timer);
 toastLike.timer=setTimeout(function(){host.className='toast'},1800);
}
function refreshFilterUi(){
 var kpis=document.getElementById('kpis');
 if(kpis){kpis.innerHTML=kpiHtml()}
 var chips=document.querySelectorAll('#filters .filter');
 for(var i=0;i<chips.length;i++){chips[i].textContent=chipLabel(chips[i].getAttribute('data-f'));chips[i].classList.toggle('on',chips[i].getAttribute('data-f')===state.filter)}
}
function setFilter(f){
 state.filter=f;
 runSearch();
 state.sel=state.match.length?state.match[0]:-1;
 selectHash();
 renderSide();
 renderDetail();
 refreshFilterUi();
}
function selectHash(){
 if(state.sel<0){return}
 try{history.replaceState(null,'','#'+encodeURIComponent(data.tables[state.sel].n))}catch(e){}
}
function fromHash(){
 var raw='';
 try{raw=decodeURIComponent((location.hash||'').replace(/^#/,''))}catch(e){raw=''}
 if(!raw){state.colTarget='';return -1}
 var slash=raw.indexOf('/');
 var tPart=slash>=0?raw.slice(0,slash):raw;
 state.colTarget=slash>=0?raw.slice(slash+1).toLowerCase():'';
 var key=tPart.toLowerCase();
 for(var i=0;i<data.tables.length;i++){if(data.tables[i].n.toLowerCase()===key){return i}}
 return -1;
}
function renderCmdkList(){
 var list=document.getElementById('cmdk-list');
 if(!list){return}
 if(!haystack){buildHaystack()}
 var q=state.cmdkQ.trim().toLowerCase();
 var scored=[];
 data.tables.forEach(function(tb,i){
  var sc=fuzzyScore(haystack[i],q);
  if(tb.n.toLowerCase().indexOf(q)>=0){sc+=40}
  if(sc>0){scored.push([sc,i])}
 });
 scored.sort(function(a,b){return b[0]-a[0]||a[1]-b[1]});
 state.cmdkHits=scored.slice(0,24).map(function(x){return x[1]});
 if(state.cmdkIdx>=state.cmdkHits.length){state.cmdkIdx=0}
 if(!state.cmdkHits.length){list.innerHTML='<p class="empty">'+esc(t('cmdkEmpty'))+'</p>';return}
 list.innerHTML=state.cmdkHits.map(function(ti,k){
  var tb=data.tables[ti];
  var secBadge=(tb.sec&&(tb.sec==='L3'||tb.sec==='L4'))?'<span class="badge sec-'+esc(tb.sec.toLowerCase())+'">'+esc(tb.sec)+'</span>':'';
  var sub=[tb.ly,text(tb.c).trim()||t('noComment'),fmt(t('fieldsCount'),{n:tb.cs.length}),tb.iss.length?fmt(t('issueCount'),{n:tb.iss.length}):''].filter(Boolean).join(' · ');
  return '<button type="button" role="option" aria-selected="'+(k===state.cmdkIdx?'true':'false')+'" id="cmdk-opt-'+k+'" class="cmdk-item'+(k===state.cmdkIdx?' on':'')+'" data-cmdk="'+ti+'"><span class="cmdk-item-top"><span>'+esc(tb.n)+'</span><span class="badge">'+esc(t(tb.k))+'</span>'+secBadge+'</span><span class="cmdk-item-sub">'+esc(sub)+'</span></button>';
 }).join('');
 var activeEl=list.querySelector('.cmdk-item.on');
 if(activeEl&&activeEl.scrollIntoView){activeEl.scrollIntoView({block:'nearest'})}
}
function openCmdk(){
 state.cmdkOpen=true;
 state.cmdkQ='';
 state.cmdkIdx=0;
 var mask=document.getElementById('cmdk-mask');
 var inp=document.getElementById('cmdk-input');
 if(mask){mask.className='cmdk-mask open'}
 renderCmdkList();
 if(inp){inp.value='';inp.focus()}
}
function closeCmdk(){
 state.cmdkOpen=false;
 var mask=document.getElementById('cmdk-mask');
 if(mask){mask.className='cmdk-mask'}
}
function jumpToTable(idx){
 state.mode='detail';
 state.sel=idx;
 closeCmdk();
 selectHash();
 renderSide();
 renderDetail();
 var item=document.querySelector('.side-item.on');
 if(item&&item.scrollIntoView){item.scrollIntoView({block:'nearest'})}
}
function render(){
 document.documentElement.lang=lang==='zh'?'zh-CN':'en';
 document.documentElement.setAttribute('data-theme',theme);
 document.documentElement.setAttribute('data-accent',accent);
 document.title=t('title');
 var swatches=ACCENTS.map(function(ac){return '<button type="button" class="accent-dot'+(accent===ac?' on':'')+'" data-ac="'+ac+'" title="'+ac+'" aria-label="'+ac+'"></button>'}).join('');
 app.innerHTML='<header class="top brandbar"><div class="brand-id"><span class="brand-logo">'+data.bm+'</span><span class="brand-name">'+esc(data.bn)+'</span><span class="brand-version">v'+esc(data.bv)+'</span><span class="brand-title">'+esc(t('title'))+'</span></div>'
  +'<input class="search" id="search" type="search" autocomplete="off" placeholder="'+esc(t('search'))+'（Ctrl+K）" value="'+esc(state.q)+'">'
  +'<div class="top-tools">'
  +'<div class="mode-switch"><button type="button" class="vtab'+(state.audience==='biz'?' on':'')+'" data-aud="biz">'+esc(t('audBiz'))+'</button><button type="button" class="vtab'+(state.audience==='dev'?' on':'')+'" data-aud="dev">'+esc(t('audDev'))+'</button></div>'
  +'<div class="view-switch"><button type="button" class="vtab'+(state.mode==='detail'?' on':'')+'" data-mode="detail">'+esc(t('viewDetail'))+'</button><button type="button" class="vtab'+(state.mode==='er'?' on':'')+'" data-mode="er">'+esc(t('viewEr'))+'</button></div>'
  +'<div class="accent-swatches">'+swatches+'</div>'
  +'<button type="button" class="toggle" id="theme-toggle">'+esc(t(theme==='dark'?'themeLight':'themeDark'))+'</button>'
  +'<button type="button" class="toggle" id="toggle">'+(lang==='zh'?'English':'中文')+'</button></div></header>'
  +'<div class="kpis" id="kpis">'+kpiHtml()+'</div>'
  +'<div class="stats">'+esc(fmt(t('generated'),{time:data.generated_at,source:data.source_label}))+'</div>'
  +'<div class="toast" id="toast"></div>'
  +'<div class="cmdk-mask" id="cmdk-mask"><div class="cmdk-box"><input class="cmdk-input" id="cmdk-input" type="search" autocomplete="off" placeholder="'+esc(t('cmdkPlaceholder'))+'"><div class="cmdk-list" id="cmdk-list"></div></div></div>'
  +'<div class="layout"><aside class="side"><div class="side-head">'+esc(t('tables'))+' '+state.match.length+' / '+data.tables.length+'</div><div class="filters" id="filters">'+FILTERS.map(function(f){return '<button type="button" class="filter'+(state.filter===f?' on':'')+'" data-f="'+f+'">'+esc(chipLabel(f))+'</button>'}).join('')+'<button type="button" class="gapdl" id="gapdl">'+esc(l('gapExport'))+'</button></div><div class="side-list" id="side-list"></div></aside><main class="main" id="detail"></main></div>';
 renderSide();
 renderDetail();
 var search=document.getElementById('search');
 search.addEventListener('input',function(){state.q=search.value;runSearch();state.sel=state.match.length?state.match[0]:-1;selectHash();renderSide();renderDetail()});
 search.addEventListener('keydown',function(e){
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();if(!state.match.length){return}
   var at=state.match.indexOf(state.sel);var step=e.key==='ArrowDown'?1:-1;
   state.sel=state.match[(at+step+state.match.length)%state.match.length];renderSide();renderDetail();
   var item=document.querySelector('.side-item.on');if(item){item.scrollIntoView({block:'nearest'})}}});
 var cmdkInput=document.getElementById('cmdk-input');
 cmdkInput.addEventListener('input',function(){state.cmdkQ=cmdkInput.value;state.cmdkIdx=0;renderCmdkList()});
 cmdkInput.addEventListener('keydown',function(e){
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();if(!state.cmdkHits.length){return}
   state.cmdkIdx=(state.cmdkIdx+(e.key==='ArrowDown'?1:-1)+state.cmdkHits.length)%state.cmdkHits.length;renderCmdkList();return}
  if(e.key==='Enter'){e.preventDefault();if(state.cmdkHits.length){jumpToTable(state.cmdkHits[state.cmdkIdx])}return}
  if(e.key==='Escape'){e.preventDefault();e.stopPropagation();closeCmdk();return}});
 document.getElementById('cmdk-mask').addEventListener('click',function(e){if(e.target.id==='cmdk-mask'){closeCmdk()}});
 document.getElementById('toggle').addEventListener('click',function(){lang=lang==='zh'?'en':'zh';try{localStorage.setItem('dbcanon-dict-lang',lang)}catch(e){}render()});
 document.getElementById('theme-toggle').addEventListener('click',function(){theme=theme==='dark'?'light':'dark';try{localStorage.setItem('dbcanon-dict-theme',theme)}catch(e){}render()});
 app.querySelector('.side-list').addEventListener('click',function(e){var item=e.target.closest('.side-item');if(!item){return}state.mode='detail';state.sel=Number(item.getAttribute('data-i'));selectHash();render();});
 app.addEventListener('click',function(e){if(e.target.closest('#copy')){copyForAI();return}
  if(e.target.closest('#copy-ddl')){copyDdl();return}
  if(e.target.closest('#gapdl')){if(exportGaps()){toastLike(l('gapDone'))}return}
  var acBtn=e.target.closest('[data-ac]');
  if(acBtn){accent=acBtn.getAttribute('data-ac');try{localStorage.setItem('dbcanon-dict-accent',accent)}catch(err){}render();return}
  var audBtn=e.target.closest('[data-aud]');
  if(audBtn){state.audience=audBtn.getAttribute('data-aud');try{localStorage.setItem('dbcanon-dict-audience',state.audience)}catch(err){}render();return}
  var cmdkBtn=e.target.closest('[data-cmdk]');
  if(cmdkBtn){jumpToTable(Number(cmdkBtn.getAttribute('data-cmdk')));return}
  var linkBtn=e.target.closest('[data-copy-link]');
  if(linkBtn){var hv=linkBtn.getAttribute('data-copy-link');var fullUrl=location.href.split('#')[0]+hv;try{history.replaceState(null,'',hv)}catch(err){}copyRawText(fullUrl,function(ok){toastLike(t(ok?'copied':'copyFailed'))});return}
  var cfBtn=e.target.closest('[data-cf]');
  if(cfBtn){state.colFilter=cfBtn.getAttribute('data-cf');renderDetail();return}
  var chip=e.target.closest('[data-f]');
  if(chip){setFilter(chip.getAttribute('data-f'));return}
  var vtab=e.target.closest('[data-mode]');if(vtab){state.mode=vtab.getAttribute('data-mode');render();return}
  var erd=e.target.closest('[data-erd]');if(erd){state.erDomain=erd.getAttribute('data-erd');renderErView();return}
  var erz=e.target.closest('[data-erz]');if(erz){var act=erz.getAttribute('data-erz');state.erZoom=act==='in'?Math.min(1.8,state.erZoom+0.15):(act==='out'?Math.max(0.55,state.erZoom-0.15):1);renderErView();return}
  var node=e.target.closest('.node');if(node&&node.getAttribute('data-i')!==null){state.mode='detail';state.q='';var search=document.getElementById('search');search.value='';runSearch();state.sel=Number(node.getAttribute('data-i'));selectHash();render();}});
 app.addEventListener('change',function(e){if(e.target&&e.target.id==='er-infer'){state.erInfer=!!e.target.checked;renderErView()}});
}
document.addEventListener('keydown',function(e){if((e.ctrlKey||e.metaKey)&&(e.key==='k'||e.key==='K')){e.preventDefault();openCmdk();return}
 if(e.key==='Escape'){if(state.cmdkOpen){closeCmdk();return}var search=document.getElementById('search');if(!search){return}search.value='';state.q='';runSearch();state.sel=state.match.length?state.match[0]:-1;selectHash();renderSide();renderDetail()}});
runSearch();
var fromLink=fromHash();
state.sel=fromLink>=0?fromLink:(state.match.length?state.match[0]:-1);
render();
})();
"##;

#[cfg(test)]
mod tests {
    use super::SCRIPT;
    use crate::dictionary_style::STYLE;

    #[test]
    fn html_dictionary_25_keyboard_search_and_sensitive_badges() {
        assert!(!SCRIPT.contains("http"));
        assert!(!STYLE.contains("http"));
        assert!(!SCRIPT.contains("//"));
        assert!(!STYLE.contains("//"));

        assert!(SCRIPT.contains("ArrowDown"));
        assert!(SCRIPT.contains("ArrowUp"));
        assert!(SCRIPT.contains("Enter"));
        assert!(SCRIPT.contains("Escape"));
        assert!(SCRIPT.contains("jumpToTable"));
        assert!(SCRIPT.contains("closeCmdk"));
        assert!(SCRIPT.contains("scrollIntoView"));
        assert!(SCRIPT.contains("row-sec-l4"));
        assert!(SCRIPT.contains("row-sec-l3"));
        assert!(SCRIPT.contains("<title>"));
        assert!(SCRIPT.contains("aria-selected"));

        assert!(STYLE.contains(".cmdk-item.on"));
        assert!(STYLE.contains("inset 2.5px 0 0 var(--accent)"));
        assert!(STYLE.contains(".badge.sec-l3"));
        assert!(STYLE.contains(".badge.sec-l4"));
        assert!(STYLE.contains(".badge.pii"));
        assert!(STYLE.contains(".cols tr.row-sec-l4"));
        assert!(STYLE.contains(".mini-lineage .node:hover rect"));
    }
}

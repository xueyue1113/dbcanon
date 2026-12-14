pub const SCRIPT: &str = r##"(function(){
'use strict';
var data=JSON.parse(document.getElementById('dbcanon-data').textContent);
var T={
zh:{title:'离线数据字典',sub:'单文件离线版 · 搜索、关联与下游引用都在本文件内完成',search:'搜索表名、字段名或注释',tables:'表与视图',noMatch:'没有匹配的表，换个关键词试试',more:'还有 {n} 张表未列出，请缩小搜索范围',table:'表',view:'视图',tmp:'临时表',copy:'复制给 AI',copied:'已复制',copyFailed:'复制失败，请手动选择文本',fields:'字段',comment:'注释',type:'类型',nullable:'可空',key:'键',source:'注释来源',status:'口径状态',profile:'画像',yes:'是',no:'否',pk:'主键',uq:'唯一',none:'—',miss:'缺注释',unassigned:'未归类',confirmed:'已确认',inferred:'推断',pending:'待确认',conflict:'冲突',srcDb:'源库',srcHuman:'人工',srcAi:'AI 建议',profileDone:'空值率与去重数来自只读采样，不包含任何数据行',profilePending:'画像下一阶段：本次未采集空值率与去重数',nullRate:'空值率',distinct:'去重数',values:'低基数取值（已脱敏）',fieldsCount:'{n} 个字段',missCount:'{n} 个缺注释',issueCount:'{n} 个问题',noComment:'这张表没有表注释',relations:'关联',noRel:'未发现可画的关联：没有外键数据，也没有同名的键字段',legendFk:'实线：外键',legendView:'实线：视图引用（已解析）',legendInfer:'虚线：同名字段推断（未确认）',outer:'外圈：2 跳邻居',omitted:'另有 {n} 个关联未画出',clickHint:'点击节点可跳到那张表',downstream:'下游引用',noDown:'已解析的视图与 SQL 文件里没有引用这张表',kindView:'视图',kindFile:'SQL 文件',kindRoutine:'例程',line:'第 {n} 行',refCols:'被引用的字段',issues:'问题',noIssues:'这张表的字段没有记录在案的问题',open:'待处理',resolved:'已处置',high:'高',medium:'中',low:'低',involved:'涉及字段',notes:'说明',noteRel:'虚线关联只是根据“同名的键字段”推断，未经过确认；同名超过 20 张表的字段不参与推断，每张表最多画 12 个直接关联。',noteNoFk:'本次没有外键数据，实线只来自已解析的视图引用。',noteNoDs:'本次没有解析视图与 SQL 文件，因此没有下游引用。',noteDs:'下游引用只统计解析成功的查询；只有带表名或别名前缀的列才归到具体字段，不带前缀的列和 SELECT * 只计入表。',notePartial:'有 {n} 条非查询语句（如 INSERT … SELECT）只按 FROM 和 JOIN 定位了表，未归到字段。',noteFail:'有 {n} 个来源未能解析，未计入下游引用。',noteNoReg:'本次没有口径记录，字段不显示口径状态与问题。',copyHead:'表 {name}（{kind}）',copyComment:'表注释：{text}',copyCols:'字段：',copyRel:'关联：',copyDown:'下游引用：',copyInfer:'推断',copySource:'来源',noneText:'无',stats:'{t} 张表 · {v} 个视图 · {f} 个字段 · {m} 个字段缺注释 · {mc} 张表缺表注释 · {i} 个记录在案的问题',generated:'生成时间 {time} · 来源 {source}'},
en:{title:'Offline Data Dictionary',sub:'Single-file offline edition · search, relations and downstream references all run inside this file',search:'Search tables, columns or comments',tables:'Tables and views',noMatch:'No table matches, try another keyword',more:'{n} more tables not shown, narrow the search',table:'table',view:'view',tmp:'temporary',copy:'Copy for AI',copied:'Copied',copyFailed:'Copy failed, please select the text manually',fields:'Columns',comment:'Comment',type:'Type',nullable:'Nullable',key:'Key',source:'Comment source',status:'Status',profile:'Profile',yes:'yes',no:'no',pk:'PK',uq:'unique',none:'—',miss:'no comment',unassigned:'unassigned',confirmed:'Confirmed',inferred:'Inferred',pending:'Pending',conflict:'Conflict',srcDb:'Source DB',srcHuman:'Human',srcAi:'AI suggestion',profileDone:'Null rate and distinct counts come from read-only sampling and include no data rows',profilePending:'Profiling comes in a later phase: null rate and distinct counts were not collected',nullRate:'null rate',distinct:'distinct',values:'low-cardinality values (masked)',fieldsCount:'{n} columns',missCount:'{n} without comment',issueCount:'{n} issues',noComment:'This table has no comment',relations:'Relations',noRel:'No relation to draw: no foreign key data and no shared key column',legendFk:'Solid: foreign key',legendView:'Solid: view dependency (parsed)',legendInfer:'Dashed: inferred from a shared column name (unconfirmed)',outer:'Outer ring: 2-hop neighbours',omitted:'{n} more relations not drawn',clickHint:'Click a node to open that table',downstream:'Downstream references',noDown:'No parsed view or SQL file references this table',kindView:'view',kindFile:'SQL file',kindRoutine:'routine',line:'line {n}',refCols:'Referenced columns',issues:'Issues',noIssues:'No recorded issues on the columns of this table',open:'Open',resolved:'Resolved',high:'high',medium:'medium',low:'low',involved:'Columns',notes:'Notes',noteRel:'Dashed relations are inferred only from a shared key-like column name and are not confirmed. Columns shared by more than 20 tables are skipped and at most 12 direct relations are drawn per table.',noteNoFk:'No foreign key data was provided, so solid lines come only from parsed view dependencies.',noteNoDs:'No view or SQL file was parsed, so there are no downstream references.',noteDs:'Downstream references cover parsed queries only. A column is attributed only when it is written with a table name or alias prefix; unqualified columns and SELECT * count at table level.',notePartial:'{n} non-query statements (such as INSERT … SELECT) only located tables through FROM and JOIN.',noteFail:'{n} sources could not be parsed and are not counted.',noteNoReg:'No registry was provided, so status and issues are not shown.',copyHead:'Table {name} ({kind})',copyComment:'Table comment: {text}',copyCols:'Columns:',copyRel:'Relations:',copyDown:'Downstream references:',copyInfer:'inferred',copySource:'source',noneText:'none',stats:'{t} tables · {v} views · {f} columns · {m} columns without comment · {mc} tables without comment · {i} recorded issues',generated:'Generated {time} · source {source}'}};
var K={same_name_different_meaning:['同名字段不同含义','Same column name, different meanings'],sql_parse_failure:['SQL 解析失败','SQL parse failure'],metric_conflict:['指标口径冲突','Metric conflict'],missing_table_comment:['缺表注释','Missing table comment'],missing_column_comment:['缺字段注释','Missing column comment'],duplicate_table_name:['表名重复','Duplicate table name'],cross_table_field_name:['跨表同名字段','Cross-table column name'],source_failure:['来源读取失败','Source failure']};
var L={zh:{brandHint:'单文件离线 · 本机生成',gapExport:'导出缺口清单',gapDone:'已导出缺口清单',gapName:'dbcanon-字段缺口.csv',all:'全部',miss_table:'缺表注释',miss_col:'缺字段注释',issue:'有问题',view:'视图',tables:'表',views:'视图',columns:'字段',issues:'问题'},en:{brandHint:'single file offline · generated locally',gapExport:'Export gap list',gapDone:'Gap list exported',gapName:'dbcanon-field-gaps.csv',all:'All',miss_table:'Missing table comment',miss_col:'Missing column comment',issue:'With issues',view:'Views',tables:'Tables',views:'Views',columns:'Columns',issues:'Issues'}};
var FILTERS=['all','miss_table','miss_col','issue','view'];
var lang='zh';
try{lang=localStorage.getItem('dbcanon-dict-lang')||data.lang||'zh'}catch(e){lang=data.lang||'zh'}
if(lang!=='en'){lang='zh'}
function t(k){return T[lang][k]||k}
function fmt(s,o){return s.replace(/\{(\w+)\}/g,function(m,k){return o[k]===undefined?m:o[k]})}
function esc(v){return String(v===null||v===undefined?'':v).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;')}
function kindLabel(k){return K[k]?K[k][lang==='zh'?0:1]:k}
function l(k){return L[lang][k]||k}
function brandBar(){return '<div class="brandbar"><span class="brand-logo">'+data.bm+'</span><span class="brand-name">'+esc(data.bn)+'</span><span class="brand-version">v'+esc(data.bv)+'</span><span class="brand-hint">'+esc(l('brandHint'))+'</span></div>'}
var app=document.getElementById('app');
var state={q:'',sel:-1,match:[],filter:'all'};
var haystack=null;
function text(v){return v===null||v===undefined?'':String(v)}
function buildHaystack(){haystack=data.tables.map(function(tb){var parts=[tb.n,text(tb.c)];tb.cs.forEach(function(c){parts.push(c.n);parts.push(text(c.c))});return parts.join('\n').toLowerCase()})}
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
 if(state.filter==='view'){return tb.k==='view'}
 return true;
}
function runSearch(){
 var q=state.q.trim().toLowerCase();
 if(!haystack){buildHaystack()}
 state.match=data.tables.reduce(function(acc,_,i){
  if(!passFilter(i)){return acc}
  if(!q||haystack[i].indexOf(q)>=0){return acc.concat(i)}
  return acc;
 },[]);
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
 if(p.ev&&p.ev.length){out+='<div class="chips" title="'+esc(t('values'))+'">'+p.ev.map(function(v){return '<span class="chip">'+esc(v)+'</span>'}).join('')+'</div>'}
 return out+'</td>';
}
function columnsPanel(tb,q){
 var profileHead=tb.pp?'':'<th>'+esc(t('profile'))+'</th>';
 var head='<table class="cols"><thead><tr><th>'+esc(t('fields'))+'</th><th>'+esc(t('type'))+'</th><th>'+esc(t('nullable'))+'</th><th>'+esc(t('key'))+'</th><th>'+esc(t('comment'))+'</th><th>'+esc(t('source'))+'</th><th>'+esc(t('status'))+'</th>'+profileHead+'</tr></thead><tbody>';
 var rows=tb.cs.map(function(col){
  var hit=isHit(col,q)?' hit':'';
  var comment=text(col.c).trim()?esc(col.c):'<span class="miss">'+esc(t('miss'))+'</span>';
  var keys=[];if(col.pk){keys.push(t('pk'))}if(col.uq){keys.push(t('uq'))}
  return '<tr class="'+hit.trim()+'"><td class="mono">'+esc(col.n)+'</td><td class="mono muted">'+esc(col.t)+'</td><td class="muted">'+esc(col.nu?t('yes'):t('no'))+'</td><td class="muted">'+esc(keys.join(' / ')||t('none'))+'</td><td>'+comment+'</td><td class="src">'+esc(text(col.c).trim()?srcLabel(col.src):t('none'))+'</td><td>'+(col.st?badge(col.st):'<span class="muted">'+esc(t('unassigned'))+'</span>')+(col.cp?'<div class="muted">→ '+esc(col.cp)+'</div>':'')+'</td>'+(tb.pp?'':profileCell(col,q))+'</tr>';
 }).join('');
 var note=tb.pp?'<small>'+esc(t('profilePending'))+'</small>':'<small>'+esc(t('profileDone'))+'</small>';
 return '<section class="panel"><h2>'+esc(t('fields'))+' <small>'+esc(fmt(t('fieldsCount'),{n:tb.cs.length}))+'</small>'+note+'</h2><div class="scroll">'+head+rows+'</tbody></table></div></section>';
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
function renderDetail(){
 var host=document.getElementById('detail');
 if(state.sel<0){host.innerHTML='<p class="empty">'+esc(t('noMatch'))+'</p>';return}
 var tb=data.tables[state.sel];
 var q=state.q.trim().toLowerCase();
 var badges='<span class="badge view">'+esc(t(tb.k))+'</span>'+(tb.tmp?'<span class="badge tmp">'+esc(t('tmp'))+'</span>':'')+'<span class="badge">'+esc(fmt(t('fieldsCount'),{n:tb.cs.length}))+'</span>';
 var missing=tb.cs.filter(function(c){return !text(c.c).trim()}).length;
 if(missing){badges+='<span class="badge warn">'+esc(fmt(t('missCount'),{n:missing}))+'</span>'}
 if(tb.iss.length){badges+='<span class="badge bad">'+esc(fmt(t('issueCount'),{n:tb.iss.length}))+'</span>'}
 host.innerHTML='<div class="thead"><h2 class="tname">'+esc(tb.n)+'</h2><div class="badges">'+badges+'</div><button type="button" class="copy" id="copy">'+esc(t('copy'))+'</button></div>'
  +'<p class="comment">'+(text(tb.c).trim()?esc(tb.c):'<span class="miss">'+esc(t('noComment'))+'</span>')+'</p>'
  +columnsPanel(tb,q)+graphPanel(tb,state.sel)+downstreamPanel(tb)+issuesPanel(tb)+notesPanel();
}
function copyText(){
 var tb=data.tables[state.sel];
 var lines=[fmt(t('copyHead'),{name:tb.n,kind:t(tb.k)}),fmt(t('copyComment'),{text:text(tb.c).trim()||t('noneText')}),t('copyCols')];
 tb.cs.forEach(function(c){var parts=['- '+tb.n+'.'+c.n+' '+c.t+(c.nu?'':' '+t('no')+t('nullable'))];if(c.pk){parts.push(t('pk'))}
  parts.push(text(c.c).trim()?c.c:'['+t('miss')+']');
  if(text(c.c).trim()){parts.push('('+t('copySource')+': '+srcLabel(c.src)+')')}
  if(c.st){parts.push('['+statusLabel(c.st)+(c.cp?' · '+c.cp:'')+']')}
  lines.push(parts.join(' | '))});
 var rel=tb.rel.map(function(r){var other=data.tables[r.to].n;return other+' ('+(r.kind==='same_name'?t('copyInfer')+' · '+r.column:r.kind==='foreign_key'?'FK · '+r.column:t('kindView'))+')'});
 if(rel.length){lines.push(t('copyRel'));lines=lines.concat(rel.map(function(x){return '- '+x}))}
 if(data.flags.ds){lines.push(t('copyDown'));lines=lines.concat(tb.down.length?tb.down.map(function(u){return '- '+u.c+(u.f?' ('+u.f+')':'')+' '+fmt(t('line'),{n:u.l})}):[t('noneText')])}
 return lines.join('\n');
}
function copyForAI(){
 var value=copyText();
 var button=document.getElementById('copy');
 function done(ok){button.textContent=t(ok?'copied':'copyFailed');button.className='copy'+(ok?' done':'');setTimeout(function(){button.textContent=t('copy');button.className='copy'},1800)}
 if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(value).then(function(){done(true)},function(){fallback()});return}
 fallback();
 function fallback(){var area=document.createElement('textarea');area.value=value;area.style.position='fixed';area.style.opacity='0';document.body.appendChild(area);area.select();var ok=false;try{ok=document.execCommand('copy')}catch(e){ok=false}document.body.removeChild(area);done(ok)}
}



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
 var chips=document.querySelectorAll('.filter');
 for(var i=0;i<chips.length;i++){chips[i].textContent=chipLabel(chips[i].getAttribute('data-f'))}
 var chips=document.querySelectorAll('.filter');
 for(var i=0;i<chips.length;i++){chips[i].classList.toggle('on',chips[i].getAttribute('data-f')===state.filter)}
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
 if(!raw){return -1}
 var key=raw.toLowerCase();
 for(var i=0;i<data.tables.length;i++){if(data.tables[i].n.toLowerCase()===key){return i}}
 return -1;
}
function render(){
 document.documentElement.lang=lang==='zh'?'zh-CN':'en';
 document.title=t('title');
 var c=data.counts;
 app.innerHTML=brandBar()+'<header class="top"><div class="brand"><h1>'+esc(t('title'))+'</h1><p>'+esc(t('sub'))+'</p></div>'
  +'<input class="search" id="search" type="search" autocomplete="off" placeholder="'+esc(t('search'))+'（Ctrl+K）" value="'+esc(state.q)+'">'
  +'<button type="button" class="toggle" id="toggle">'+(lang==='zh'?'English':'中文')+'</button></header>'
  +'<div class="kpis" id="kpis">'+kpiHtml()+'</div>'
  +'<div class="stats">'+esc(fmt(t('generated'),{time:data.generated_at,source:data.source_label}))+'</div>'
 +'<div class="toast" id="toast"></div>'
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
 document.getElementById('toggle').addEventListener('click',function(){lang=lang==='zh'?'en':'zh';try{localStorage.setItem('dbcanon-dict-lang',lang)}catch(e){}render()});
 app.querySelector('.side-list').addEventListener('click',function(e){var item=e.target.closest('.side-item');if(!item){return}state.sel=Number(item.getAttribute('data-i'));selectHash();renderSide();renderDetail()});
 app.addEventListener('click',function(e){if(e.target.closest('#copy')){copyForAI();return}
  if(e.target.closest('#gapdl')){if(exportGaps()){toastLike(l('gapDone'))}return}
  var chip=e.target.closest('[data-f]');
  if(chip){setFilter(chip.getAttribute('data-f'));return}
  var node=e.target.closest('.node');if(node&&node.getAttribute('data-i')!==null){state.q='';var search=document.getElementById('search');search.value='';runSearch();state.sel=Number(node.getAttribute('data-i'));renderSide();renderDetail()}});
}
document.addEventListener('keydown',function(e){if((e.ctrlKey||e.metaKey)&&(e.key==='k'||e.key==='K')){e.preventDefault();document.getElementById('search').focus();return}
 if(e.key==='Escape'){var search=document.getElementById('search');if(!search){return}search.value='';state.q='';runSearch();state.sel=state.match.length?state.match[0]:-1;selectHash();renderSide();renderDetail()}});
runSearch();
var fromLink=fromHash();
state.sel=fromLink>=0?fromLink:(state.match.length?state.match[0]:-1);
render();
})();
"##;

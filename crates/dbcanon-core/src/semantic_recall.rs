use std::collections::BTreeSet;

const SYNONYM_GROUPS: &[&[&str]] = &[
    &[
        "复购",
        "回购",
        "二次购买",
        "repurchase",
        "repeat_buy",
        "repeat_order",
        "rebuy",
    ],
    &[
        "客单价",
        "平均订单金额",
        "笔单价",
        "aov",
        "avg_order_amount",
        "avg_order_value",
        "arpu",
    ],
    &[
        "核销",
        "兑换",
        "抵扣",
        "redeem",
        "redemption",
        "writeoff",
        "write_off",
        "verify",
    ],
    &[
        "门店", "店铺", "网点", "专柜", "shop", "store", "branch", "outlet", "merchant",
    ],
    &[
        "会员", "用户", "客户", "买家", "顾客", "member", "user", "customer", "buyer", "uid",
        "cust",
    ],
    &[
        "营收",
        "销售额",
        "成交额",
        "流水",
        "交易额",
        "gmv",
        "revenue",
        "sales",
        "turnover",
        "amount",
        "amt",
    ],
    &[
        "订单", "交易", "单据", "order", "trade", "trd", "txn", "ord",
    ],
    &[
        "退款",
        "退单",
        "退货",
        "售后",
        "refund",
        "return",
        "chargeback",
        "reverse",
    ],
    &[
        "商品",
        "货品",
        "单品",
        "产品",
        "sku",
        "spu",
        "product",
        "item",
        "goods",
        "merchandise",
    ],
    &[
        "优惠券",
        "卡券",
        "代金券",
        "券",
        "红包",
        "coupon",
        "voucher",
        "ticket",
    ],
    &[
        "库存",
        "仓配",
        "仓储",
        "余量",
        "stock",
        "inventory",
        "inv",
        "wms",
        "warehouse",
    ],
    &[
        "转化",
        "转化率",
        "漏斗",
        "conversion",
        "convert",
        "cvr",
        "funnel",
    ],
    &["留存", "留存率", "回访", "retention", "retain", "cohort"],
    &["活跃", "日活", "月活", "active", "dau", "mau", "wau"],
    &[
        "毛利",
        "毛利率",
        "利润",
        "净利",
        "成本",
        "profit",
        "margin",
        "gross_profit",
        "cost",
        "cogs",
    ],
    &[
        "渠道", "来源", "投放", "媒介", "channel", "source", "src", "medium", "utm",
    ],
    &[
        "员工", "职员", "人员", "工号", "staff", "employee", "emp", "hr", "worker",
    ],
    &[
        "组织",
        "部门",
        "团队",
        "机构",
        "org",
        "organization",
        "dept",
        "department",
        "team",
    ],
    &[
        "审批", "流程", "工单", "流转", "workflow", "approval", "approve", "bpm", "ticket",
    ],
    &[
        "日期", "时间", "分区", "账期", "天", "date", "time", "dt", "pt", "day", "biz_date",
    ],
    &["状态", "状态码", "阶段", "status", "state", "phase", "flag"],
    &[
        "类型", "分类", "类别", "品类", "type", "kind", "category", "cat", "class",
    ],
    &[
        "手机",
        "电话",
        "联系电话",
        "手机号",
        "phone",
        "mobile",
        "tel",
        "cellphone",
    ],
    &[
        "身份证",
        "证件号",
        "身份号",
        "id_card",
        "idcard",
        "identity",
        "ssn",
        "cert_no",
    ],
    &["地址", "收货地址", "住址", "address", "addr", "location"],
    &["邮箱", "电子邮件", "邮件", "email", "mail"],
    &[
        "支付", "付款", "实付", "收款", "pay", "payment", "paid", "pay_amt",
    ],
    &[
        "结算",
        "对账",
        "清分",
        "账单",
        "settle",
        "settlement",
        "reconcile",
        "billing",
    ],
    &[
        "物流",
        "发货",
        "运单",
        "配送",
        "快递",
        "logistics",
        "delivery",
        "shipment",
        "express",
        "tracking",
    ],
    &[
        "促销",
        "活动",
        "营销",
        "满减",
        "promo",
        "promotion",
        "campaign",
        "mkt",
        "marketing",
    ],
    &[
        "财务", "凭证", "科目", "总账", "分录", "finance", "fico", "ledger", "voucher", "gl",
        "account",
    ],
    &[
        "折扣", "优惠", "减免", "让利", "discount", "disc", "rebate", "deduct",
    ],
    &[
        "数量", "件数", "销量", "个数", "qty", "quantity", "count", "cnt", "num", "volume",
    ],
    &[
        "价格",
        "单价",
        "售价",
        "标价",
        "price",
        "unit_price",
        "list_price",
        "msrp",
    ],
    &["供应商", "厂商", "供货商", "vendor", "supplier", "provider"],
    &["采购", "进货", "采买", "purchase", "procurement", "po"],
    &[
        "城市", "地区", "区域", "省份", "大区", "city", "region", "area", "province", "district",
    ],
    &["品牌", "牌子", "brand"],
    &[
        "标签", "画像", "分群", "tag", "label", "profile", "segment", "persona",
    ],
    &[
        "积分",
        "点数",
        "等级",
        "成长值",
        "point",
        "points",
        "score",
        "tier",
        "level",
    ],
    &[
        "余额", "账户", "钱包", "充值", "balance", "wallet", "recharge", "deposit",
    ],
    &[
        "客流",
        "访问",
        "浏览",
        "曝光",
        "pv",
        "uv",
        "visit",
        "view",
        "impression",
        "traffic",
    ],
    &["点击", "点击率", "click", "ctr"],
    &[
        "下单",
        "提交订单",
        "成交",
        "checkout",
        "place_order",
        "deal",
        "closed",
    ],
    &[
        "客诉",
        "投诉",
        "反馈",
        "评价",
        "评分",
        "complaint",
        "feedback",
        "review",
        "rating",
    ],
    &["合约", "合同", "协议", "contract", "agreement"],
    &["发票", "开票", "税额", "税务", "invoice", "tax", "vat"],
    &[
        "预算", "目标", "指标", "考核", "budget", "target", "kpi", "okr", "metric",
    ],
    &[
        "异常",
        "风险",
        "风控",
        "欺诈",
        "黑名单",
        "risk",
        "fraud",
        "anomaly",
        "blacklist",
    ],
    &[
        "创建",
        "新增",
        "注册",
        "create",
        "created_at",
        "register",
        "signup",
        "reg",
    ],
    &[
        "更新",
        "修改",
        "变更",
        "update",
        "updated_at",
        "modify",
        "change",
    ],
    &[
        "删除",
        "注销",
        "下架",
        "失效",
        "delete",
        "deleted",
        "cancel",
        "cancelled",
        "inactive",
    ],
    &[
        "姓名",
        "名称",
        "名字",
        "真实姓名",
        "name",
        "real_name",
        "title",
        "nickname",
    ],
    &[
        "编码",
        "编号",
        "主键",
        "唯一键",
        "code",
        "no",
        "id",
        "pk",
        "key",
    ],
    &[
        "备注",
        "说明",
        "描述",
        "注释",
        "comment",
        "desc",
        "description",
        "remark",
        "note",
    ],
    &["月度", "每月", "月报", "month", "monthly", "ym", "mtd"],
    &["年度", "每年", "年报", "year", "yearly", "annual", "ytd"],
    &["季度", "每季", "quarter", "quarterly", "qtr"],
    &["周度", "每周", "周报", "week", "weekly", "wtd"],
    &["明细", "流水表", "事实表", "detail", "dwd", "fact", "log"],
    &["汇总", "宽表", "聚合", "summary", "agg", "dws", "rollup"],
    &[
        "看板",
        "报表",
        "大屏",
        "仪表盘",
        "dashboard",
        "report",
        "rpt",
        "ads",
        "bi",
    ],
    &[
        "维度",
        "字典",
        "维表",
        "维值",
        "dim",
        "dimension",
        "dict",
        "codeset",
    ],
    &["原始", "贴源", "同步", "ods", "raw", "stg", "staging"],
    &[
        "净额",
        "净营收",
        "实收",
        "net",
        "net_sales",
        "net_amount",
        "net_revenue",
    ],
];

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}'
    )
}

pub fn tokenize_raw(query: &str) -> Vec<String> {
    let lower = query.to_lowercase();
    let mut tokens = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ascii_buf = String::new();
    let mut cjk_buf: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
        if buf.len() >= 2 {
            let tok = std::mem::take(buf);
            if seen.insert(tok.clone()) {
                out.push(tok);
            }
        } else {
            buf.clear();
        }
    };

    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
        if buf.is_empty() {
            return;
        }
        let full: String = buf.iter().collect();
        if buf.len() >= 2 && buf.len() <= 6 && seen.insert(full.clone()) {
            out.push(full);
        }
        if buf.len() >= 2 {
            for win in buf.windows(2) {
                let bg: String = win.iter().collect();
                if seen.insert(bg.clone()) {
                    out.push(bg);
                }
            }
        }
        if buf.len() >= 3 {
            for win in buf.windows(3) {
                let tg: String = win.iter().collect();
                if seen.insert(tg.clone()) {
                    out.push(tg);
                }
            }
        }
        buf.clear();
    };

    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk_buf, &mut tokens, &mut seen);
            ascii_buf.push(ch);
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
            cjk_buf.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
            flush_cjk(&mut cjk_buf, &mut tokens, &mut seen);
        }
    }
    flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
    flush_cjk(&mut cjk_buf, &mut tokens, &mut seen);
    tokens
}

fn term_matches_query(term: &str, query_lower: &str, raw_tokens: &[String]) -> bool {
    let t = term.trim().to_lowercase();
    if t.is_empty() {
        return false;
    }
    if t.chars().any(is_cjk) {
        return t.chars().count() >= 2 && query_lower.contains(&t);
    }
    if t.contains('_') {
        return query_lower.contains(&t) || raw_tokens.iter().any(|tok| tok == &t);
    }
    raw_tokens.iter().any(|tok| tok == &t)
}

pub fn expand_query_terms(query: &str, glossary_aliases: &[(String, Vec<String>)]) -> Vec<String> {
    let query_lower = query.to_lowercase();
    let raw_tokens = tokenize_raw(query);
    let mut expanded = Vec::new();
    let mut seen = BTreeSet::new();

    for tok in &raw_tokens {
        if seen.insert(tok.clone()) {
            expanded.push(tok.clone());
        }
    }

    for group in SYNONYM_GROUPS {
        let matched = group
            .iter()
            .any(|term| term_matches_query(term, &query_lower, &raw_tokens));
        if matched {
            for term in *group {
                let norm = term.to_lowercase();
                if seen.insert(norm.clone()) {
                    expanded.push(norm);
                }
            }
        }
    }

    for (canonical, aliases) in glossary_aliases {
        let mut group_terms = vec![canonical.as_str()];
        for alias in aliases {
            group_terms.push(alias.as_str());
        }
        let matched = group_terms
            .iter()
            .any(|term| term_matches_query(term, &query_lower, &raw_tokens));
        if matched {
            for term in group_terms {
                let norm = term.trim().to_lowercase();
                if !norm.is_empty() && seen.insert(norm.clone()) {
                    expanded.push(norm);
                }
            }
        }
    }

    expanded
}

pub fn score_text_with_synonyms(
    text: &str,
    raw_tokens: &[String],
    expanded_tokens: &[String],
) -> (u32, Vec<String>) {
    let hay = text.to_lowercase();
    let raw_set: BTreeSet<String> = raw_tokens.iter().map(|t| t.to_lowercase()).collect();
    let mut score = 0u32;
    let mut matched_synonyms = Vec::new();
    let mut seen_hits = BTreeSet::new();

    for raw in raw_tokens {
        let r = raw.to_lowercase();
        if !r.is_empty() && hay.contains(&r) && seen_hits.insert(r) {
            score += 6;
        }
    }

    for exp in expanded_tokens {
        let e = exp.to_lowercase();
        if e.is_empty() || raw_set.contains(&e) {
            continue;
        }
        if hay.contains(&e) && seen_hits.insert(e.clone()) {
            score += 3;
            matched_synonyms.push(e);
        }
    }

    (score, matched_synonyms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_chinese_to_english_synonyms() {
        let expanded = expand_query_terms("查看门店复购和客单价", &[]);
        assert!(expanded.contains(&"shop".to_string()));
        assert!(expanded.contains(&"store".to_string()));
        assert!(expanded.contains(&"repurchase".to_string()));
        assert!(expanded.contains(&"aov".to_string()));
    }

    #[test]
    fn expands_glossary_aliases_bidirectionally() {
        let aliases = vec![(
            "北极星指标".to_string(),
            vec!["north_star".to_string(), "active_paid_users".to_string()],
        )];
        let expanded = expand_query_terms("查询北极星指标趋势", &aliases);
        assert!(expanded.contains(&"north_star".to_string()));
        assert!(expanded.contains(&"active_paid_users".to_string()));
    }

    #[test]
    fn scores_exact_higher_than_synonym() {
        let raw = tokenize_raw("复购率");
        let expanded = expand_query_terms("复购率", &[]);
        let (exact_score, _) =
            score_text_with_synonyms("ads_member_repurchase 复购率", &raw, &expanded);
        let (syn_score, syns) = score_text_with_synonyms("ads_member_repurchase", &raw, &expanded);
        assert!(exact_score > syn_score);
        assert!(syns.contains(&"repurchase".to_string()));
    }
}

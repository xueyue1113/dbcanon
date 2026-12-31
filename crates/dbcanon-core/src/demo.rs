use std::fs;
use std::path::Path;

use dbcanon_types::governance::{
    ColumnGovernance, GovernanceDocument, MaskPolicy, PiiCategory, PiiState, SecurityLevel,
    TableGovernance,
};
use dbcanon_types::standards::{
    GlossaryDocument, GlossaryTerm, LayerSpec, LayersDocument, MetricKind, MetricSpec,
    MetricsDocument, SubjectDomain, WordRoot, STANDARDS_SCHEMA_VERSION,
};
use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

use crate::ai_requests::{
    ai_requests_index_path, submit_request_at, AiRequestInput, AiRequestKind, AiRequestPriority,
};
use crate::governance::save_governance;
use crate::lineage::{analyze_files, save_graph, LineageInputFile};
use crate::project::{ProjectMeta, ProjectPaths, StoredSqlDocuments};
use crate::query_heat::{analyze_query_log, save_query_heat};
use crate::standards::{save_glossary, save_layers, save_metrics, DBCANON_DIR};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoInitSummary {
    pub project_root: String,
    pub db_path: String,
    pub table_count: usize,
    pub saved_sql_count: usize,
    pub lineage_graph_count: usize,
    pub metric_count: usize,
    pub open_ai_requests: usize,
}

fn col(
    name: &str,
    data_type: &str,
    nullable: bool,
    comment: Option<&str>,
    primary_key: bool,
    unique: bool,
) -> ColumnMeta {
    ColumnMeta {
        name: name.to_string(),
        data_type: data_type.to_string(),
        nullable,
        comment: comment.map(str::to_string),
        primary_key,
        unique,
        comment_source: comment.map(|_| "source_db".to_string()),
    }
}

fn build_demo_catalog() -> Catalog {
    Catalog {
        tables: vec![
            TableMeta {
                name: "ods_orders".to_string(),
                kind: "table".to_string(),
                comment: Some("订单交易原始贴源表，记录每笔线上线下零售订单主信息".to_string()),
                columns: vec![
                    col("order_id", "TEXT", false, Some("订单唯一主键"), true, true),
                    col(
                        "user_id",
                        "INTEGER",
                        false,
                        Some("下单会员ID"),
                        false,
                        false,
                    ),
                    col(
                        "shop_id",
                        "INTEGER",
                        false,
                        Some("所属门店ID"),
                        false,
                        false,
                    ),
                    col(
                        "status",
                        "TEXT",
                        false,
                        Some("订单状态: 1-待支付 2-已支付 3-已完成 4-已取消"),
                        false,
                        false,
                    ),
                    col(
                        "amount",
                        "REAL",
                        false,
                        Some("订单实付金额(元)"),
                        false,
                        false,
                    ),
                    col(
                        "discount_amt",
                        "REAL",
                        true,
                        Some("优惠券抵扣金额(元)"),
                        false,
                        false,
                    ),
                    col(
                        "order_dt",
                        "TEXT",
                        false,
                        Some("下单日期 YYYY-MM-DD"),
                        false,
                        false,
                    ),
                    col("created_at", "TEXT", false, None, false, false),
                ],
            },
            TableMeta {
                name: "ods_users".to_string(),
                kind: "table".to_string(),
                comment: Some("会员用户原始档案表，含实名与联系方式敏感信息".to_string()),
                columns: vec![
                    col("user_id", "INTEGER", false, Some("会员唯一ID"), true, true),
                    col("username", "TEXT", false, Some("会员昵称"), false, false),
                    col("phone", "TEXT", true, Some("绑定手机号"), false, true),
                    col("id_card", "TEXT", true, Some("身份证号"), false, false),
                    col("email", "TEXT", true, Some("电子邮箱"), false, false),
                    col("address", "TEXT", true, Some("默认收货地址"), false, false),
                    col("tier", "TEXT", false, None, false, false),
                    col("register_dt", "TEXT", false, Some("注册日期"), false, false),
                ],
            },
            TableMeta {
                name: "ods_order_items".to_string(),
                kind: "table".to_string(),
                comment: Some("订单商品明细贴源表".to_string()),
                columns: vec![
                    col("item_id", "INTEGER", false, Some("明细主键"), true, true),
                    col("order_id", "TEXT", false, Some("关联订单ID"), false, false),
                    col("sku_id", "TEXT", false, Some("商品SKU编码"), false, false),
                    col("qty", "INTEGER", false, Some("购买件数"), false, false),
                    col(
                        "unit_price",
                        "REAL",
                        false,
                        Some("成交单价(元)"),
                        false,
                        false,
                    ),
                    col(
                        "amount",
                        "REAL",
                        false,
                        Some("行项目应付金额(分)"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "ods_coupons".to_string(),
                kind: "table".to_string(),
                comment: Some("优惠券发放与核销流水表".to_string()),
                columns: vec![
                    col("coupon_id", "TEXT", false, Some("卡券唯一ID"), true, true),
                    col(
                        "user_id",
                        "INTEGER",
                        false,
                        Some("领券会员ID"),
                        false,
                        false,
                    ),
                    col(
                        "order_id",
                        "TEXT",
                        true,
                        Some("核销关联订单ID"),
                        false,
                        false,
                    ),
                    col(
                        "face_value",
                        "REAL",
                        false,
                        Some("券面额(元)"),
                        false,
                        false,
                    ),
                    col(
                        "status",
                        "TEXT",
                        false,
                        Some("卡券状态: issued/redeemed/expired"),
                        false,
                        false,
                    ),
                    col("issued_dt", "TEXT", false, Some("发券日期"), false, false),
                    col("redeemed_dt", "TEXT", true, Some("核销日期"), false, false),
                ],
            },
            TableMeta {
                name: "dim_shop".to_string(),
                kind: "table".to_string(),
                comment: Some("门店维度表，包含大区城市与门店类型".to_string()),
                columns: vec![
                    col("shop_id", "INTEGER", false, Some("门店ID"), true, true),
                    col("shop_name", "TEXT", false, Some("门店名称"), false, false),
                    col("region", "TEXT", false, Some("所属大区"), false, false),
                    col("city", "TEXT", false, Some("所在城市"), false, false),
                    col(
                        "shop_type",
                        "TEXT",
                        false,
                        Some("门店业态: direct/franchise/online"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "dim_sku".to_string(),
                kind: "table".to_string(),
                comment: Some("商品SKU维度表".to_string()),
                columns: vec![
                    col("sku_id", "TEXT", false, Some("SKU编码"), true, true),
                    col("sku_name", "TEXT", false, Some("商品名称"), false, false),
                    col(
                        "category",
                        "TEXT",
                        false,
                        Some("商品一级类目"),
                        false,
                        false,
                    ),
                    col("brand", "TEXT", false, Some("品牌名称"), false, false),
                    col(
                        "cost_price",
                        "REAL",
                        false,
                        Some("采购成本价(元)"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "dim_date".to_string(),
                kind: "table".to_string(),
                comment: Some("日期维度日历表".to_string()),
                columns: vec![
                    col("dt", "TEXT", false, Some("日期 YYYY-MM-DD"), true, true),
                    col("year_num", "INTEGER", false, Some("年份"), false, false),
                    col("month_num", "INTEGER", false, Some("月份"), false, false),
                    col(
                        "is_weekend",
                        "INTEGER",
                        false,
                        Some("是否周末"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "dwd_trd_order_detail".to_string(),
                kind: "table".to_string(),
                comment: Some("交易明细事实宽表，关联订单主表、商品与门店维度".to_string()),
                columns: vec![
                    col("order_id", "TEXT", false, Some("订单ID"), false, false),
                    col("user_id", "INTEGER", false, Some("会员ID"), false, false),
                    col("shop_id", "INTEGER", false, Some("门店ID"), false, false),
                    col("sku_id", "TEXT", false, Some("SKU编码"), false, false),
                    col(
                        "status",
                        "TEXT",
                        false,
                        Some("标准状态: paid/refunded/cancelled"),
                        false,
                        false,
                    ),
                    col(
                        "amount",
                        "REAL",
                        false,
                        Some("订单净成交额GMV(元)"),
                        false,
                        false,
                    ),
                    col("qty", "INTEGER", false, Some("商品件数"), false, false),
                    col(
                        "order_dt",
                        "TEXT",
                        false,
                        Some("业务日期分区"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "dwd_usr_member_profile".to_string(),
                kind: "table".to_string(),
                comment: Some("会员画像明细表，汇总累计订单与复购特征".to_string()),
                columns: vec![
                    col("user_id", "INTEGER", false, Some("会员ID"), true, true),
                    col("phone", "TEXT", true, Some("脱敏手机号"), false, false),
                    col("tier", "TEXT", false, Some("会员等级"), false, false),
                    col(
                        "total_orders",
                        "INTEGER",
                        false,
                        Some("历史总成交单量"),
                        false,
                        false,
                    ),
                    col(
                        "total_gmv",
                        "REAL",
                        false,
                        Some("累计消费总额(元)"),
                        false,
                        false,
                    ),
                    col(
                        "first_order_dt",
                        "TEXT",
                        true,
                        Some("首单日期"),
                        false,
                        false,
                    ),
                    col(
                        "last_order_dt",
                        "TEXT",
                        true,
                        Some("末次下单日期"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "dws_shp_daily_sales".to_string(),
                kind: "table".to_string(),
                comment: Some("门店日度销售汇总表，支撑营收、客单价与毛利分析".to_string()),
                columns: vec![
                    col("dt", "TEXT", false, Some("统计日期"), false, false),
                    col("shop_id", "INTEGER", false, Some("门店ID"), false, false),
                    col("region", "TEXT", false, Some("大区"), false, false),
                    col(
                        "order_cnt",
                        "INTEGER",
                        false,
                        Some("成交订单数"),
                        false,
                        false,
                    ),
                    col(
                        "buyer_cnt",
                        "INTEGER",
                        false,
                        Some("下单会员数"),
                        false,
                        false,
                    ),
                    col("gmv", "REAL", false, Some("日总成交额(元)"), false, false),
                    col(
                        "net_amount",
                        "REAL",
                        false,
                        Some("日净实收(元)"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "ads_gmv_dashboard".to_string(),
                kind: "table".to_string(),
                comment: Some("经营GMV大屏看板宽表，面向管理层日报与客单价监控".to_string()),
                columns: vec![
                    col("dt", "TEXT", false, Some("看板日期"), false, false),
                    col("region", "TEXT", false, Some("大区名称"), false, false),
                    col("gmv", "REAL", false, Some("成交总额GMV(元)"), false, false),
                    col("aov", "REAL", false, Some("客单价(元)"), false, false),
                    col("order_cnt", "INTEGER", false, Some("订单量"), false, false),
                    col(
                        "coupon_redeem_rate",
                        "REAL",
                        true,
                        Some("优惠券核销率"),
                        false,
                        false,
                    ),
                ],
            },
            TableMeta {
                name: "ads_member_repurchase".to_string(),
                kind: "table".to_string(),
                comment: Some("会员复购率分析主题表，衡量老客留存与回购周期".to_string()),
                columns: vec![
                    col("dt", "TEXT", false, Some("统计月份"), false, false),
                    col("tier", "TEXT", false, Some("会员等级"), false, false),
                    col(
                        "active_members",
                        "INTEGER",
                        false,
                        Some("活跃购客数"),
                        false,
                        false,
                    ),
                    col(
                        "repurchase_members",
                        "INTEGER",
                        false,
                        Some("复购会员数"),
                        false,
                        false,
                    ),
                    col(
                        "repurchase_rate",
                        "REAL",
                        false,
                        Some("复购率"),
                        false,
                        false,
                    ),
                ],
            },
        ],
        foreign_keys: Default::default(),
    }
}

fn build_demo_annotations() -> &'static str {
    "tables:\n  ods_orders:\n    columns:\n      created_at:\n        comment: 订单创建时间(UTC)\n        source: human\n        confirmed: true\n  ods_users:\n    columns:\n      tier:\n        comment: 会员等级: normal/silver/gold/vip\n        source: ai\n        confidence: 0.92\n        confirmed: false\n"
}

fn build_demo_governance() -> GovernanceDocument {
    let mut doc = GovernanceDocument::default();
    let mut user_cols = std::collections::BTreeMap::new();
    user_cols.insert(
        "phone".to_string(),
        ColumnGovernance {
            security_level: Some(SecurityLevel::L3),
            pii_state: Some(PiiState::Confirmed),
            pii_category: Some(PiiCategory::Phone),
            mask_policy: Some(MaskPolicy::Partial),
            ..ColumnGovernance::default()
        },
    );
    user_cols.insert(
        "id_card".to_string(),
        ColumnGovernance {
            security_level: Some(SecurityLevel::L4),
            pii_state: Some(PiiState::Confirmed),
            pii_category: Some(PiiCategory::IdCard),
            mask_policy: Some(MaskPolicy::Redact),
            ..ColumnGovernance::default()
        },
    );
    user_cols.insert(
        "email".to_string(),
        ColumnGovernance {
            security_level: Some(SecurityLevel::L3),
            pii_state: Some(PiiState::Confirmed),
            pii_category: Some(PiiCategory::Email),
            mask_policy: Some(MaskPolicy::Partial),
            ..ColumnGovernance::default()
        },
    );
    user_cols.insert(
        "address".to_string(),
        ColumnGovernance {
            security_level: Some(SecurityLevel::L3),
            pii_state: Some(PiiState::Suspected),
            pii_category: Some(PiiCategory::Address),
            mask_policy: Some(MaskPolicy::Partial),
            ..ColumnGovernance::default()
        },
    );
    doc.tables.insert(
        "ods_users".to_string(),
        TableGovernance {
            security_level: Some(SecurityLevel::L4),
            owner: Some("crm-data-team".to_string()),
            domain: Some("member".to_string()),
            tags: vec!["pii".to_string(), "ods".to_string()],
            columns: user_cols,
        },
    );

    let mut profile_cols = std::collections::BTreeMap::new();
    profile_cols.insert(
        "phone".to_string(),
        ColumnGovernance {
            security_level: Some(SecurityLevel::L3),
            pii_state: Some(PiiState::Confirmed),
            pii_category: Some(PiiCategory::Phone),
            mask_policy: Some(MaskPolicy::Partial),
            ..ColumnGovernance::default()
        },
    );
    doc.tables.insert(
        "dwd_usr_member_profile".to_string(),
        TableGovernance {
            security_level: Some(SecurityLevel::L3),
            owner: Some("crm-data-team".to_string()),
            domain: Some("member".to_string()),
            tags: vec!["member".to_string(), "dwd".to_string()],
            columns: profile_cols,
        },
    );

    doc.tables.insert(
        "ads_gmv_dashboard".to_string(),
        TableGovernance {
            security_level: Some(SecurityLevel::L2),
            owner: Some("bi-retail-team".to_string()),
            domain: Some("trade".to_string()),
            tags: vec!["executive".to_string(), "ads".to_string()],
            columns: Default::default(),
        },
    );
    doc
}

fn build_demo_glossary() -> GlossaryDocument {
    GlossaryDocument {
        schema_version: STANDARDS_SCHEMA_VERSION.to_string(),
        roots: vec![
            WordRoot {
                root: "amt".to_string(),
                cn_name: "金额".to_string(),
                en_name: "amount".to_string(),
                forbidden_abbrs: vec!["money".to_string()],
            },
            WordRoot {
                root: "cnt".to_string(),
                cn_name: "数量".to_string(),
                en_name: "count".to_string(),
                forbidden_abbrs: vec!["num_cnt".to_string()],
            },
            WordRoot {
                root: "dt".to_string(),
                cn_name: "日期".to_string(),
                en_name: "date".to_string(),
                forbidden_abbrs: vec!["day_str".to_string()],
            },
        ],
        terms: vec![
            GlossaryTerm {
                id: "gmv".to_string(),
                cn_name: "成交总额".to_string(),
                en_name: "gmv".to_string(),
                abbr: "gmv".to_string(),
                roots: vec!["amt".to_string()],
                definition: "已支付且未取消订单的成交金额合计".to_string(),
                synonyms: vec![
                    "营收".to_string(),
                    "销售额".to_string(),
                    "revenue".to_string(),
                ],
                forbidden_words: vec!["毛流水".to_string()],
                domain: Some("trade".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "aov".to_string(),
                cn_name: "客单价".to_string(),
                en_name: "avg_order_amount".to_string(),
                abbr: "aov".to_string(),
                roots: vec!["amt".to_string()],
                definition: "成交总额除以成交订单数".to_string(),
                synonyms: vec!["笔单价".to_string(), "平均订单金额".to_string()],
                forbidden_words: vec![],
                domain: Some("trade".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "repurchase".to_string(),
                cn_name: "复购率".to_string(),
                en_name: "repurchase_rate".to_string(),
                abbr: "repr".to_string(),
                roots: vec!["cnt".to_string()],
                definition: "统计期内下单大于等于2次的会员占活跃购客比例".to_string(),
                synonyms: vec!["回购率".to_string(), "二次购买率".to_string()],
                forbidden_words: vec![],
                domain: Some("member".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "coupon_redeem".to_string(),
                cn_name: "优惠券核销率".to_string(),
                en_name: "coupon_redeem_rate".to_string(),
                abbr: "redeem".to_string(),
                roots: vec!["cnt".to_string()],
                definition: "已核销优惠券数量除以总发券数量".to_string(),
                synonyms: vec!["核销率".to_string(), "卡券兑换率".to_string()],
                forbidden_words: vec![],
                domain: Some("marketing".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
        ],
    }
}

fn build_demo_metrics() -> MetricsDocument {
    MetricsDocument {
        schema_version: STANDARDS_SCHEMA_VERSION.to_string(),
        metrics: vec![
            MetricSpec {
                id: "gmv".to_string(),
                name: "成交总额GMV".to_string(),
                kind: MetricKind::Atomic,
                domain: Some("trade".to_string()),
                process: Some("order_paid".to_string()),
                period: Some("daily".to_string()),
                modifiers: vec!["net".to_string()],
                formula_sql: "SUM(amount)".to_string(),
                filter_sql: Some("status = 'paid'".to_string()),
                base_tables: vec!["dwd_trd_order_detail".to_string()],
                owner: Some("bi-retail-team".to_string()),
                status: "active".to_string(),
            },
            MetricSpec {
                id: "aov".to_string(),
                name: "客单价".to_string(),
                kind: MetricKind::Derived,
                domain: Some("trade".to_string()),
                process: Some("order_paid".to_string()),
                period: Some("daily".to_string()),
                modifiers: vec!["average".to_string()],
                formula_sql: "ROUND(SUM(gmv) * 1.0 / NULLIF(SUM(order_cnt), 0), 2)".to_string(),
                filter_sql: None,
                base_tables: vec!["dws_shp_daily_sales".to_string()],
                owner: Some("bi-retail-team".to_string()),
                status: "active".to_string(),
            },
            MetricSpec {
                id: "repurchase_rate".to_string(),
                name: "会员复购率".to_string(),
                kind: MetricKind::Derived,
                domain: Some("member".to_string()),
                process: Some("retention".to_string()),
                period: Some("monthly".to_string()),
                modifiers: vec!["rate".to_string()],
                formula_sql: "ROUND(SUM(repurchase_members) * 1.0 / NULLIF(SUM(active_members), 0), 4)".to_string(),
                filter_sql: None,
                base_tables: vec!["ads_member_repurchase".to_string()],
                owner: Some("crm-data-team".to_string()),
                status: "active".to_string(),
            },
            MetricSpec {
                id: "coupon_redeem_rate".to_string(),
                name: "优惠券核销率".to_string(),
                kind: MetricKind::Derived,
                domain: Some("marketing".to_string()),
                process: Some("coupon_redeem".to_string()),
                period: Some("daily".to_string()),
                modifiers: vec!["rate".to_string()],
                formula_sql: "ROUND(SUM(CASE WHEN status = 'redeemed' THEN 1 ELSE 0 END) * 1.0 / NULLIF(COUNT(*), 0), 4)".to_string(),
                filter_sql: None,
                base_tables: vec!["ods_coupons".to_string()],
                owner: Some("mkt-data-team".to_string()),
                status: "active".to_string(),
            },
        ],
    }
}

fn build_demo_layers() -> LayersDocument {
    LayersDocument {
        schema_version: STANDARDS_SCHEMA_VERSION.to_string(),
        naming_template: Some("{layer}_{domain}_{entity}".to_string()),
        layers: vec![
            LayerSpec {
                code: "ODS".to_string(),
                name: "原始贴源层".to_string(),
                prefixes: vec!["ods_".to_string()],
                order: 1,
                allowed_upstream: vec![],
                ttl_days: Some(365),
            },
            LayerSpec {
                code: "DIM".to_string(),
                name: "公共维度层".to_string(),
                prefixes: vec!["dim_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string()],
                ttl_days: None,
            },
            LayerSpec {
                code: "DWD".to_string(),
                name: "明细事实层".to_string(),
                prefixes: vec!["dwd_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "DWS".to_string(),
                name: "轻度汇总层".to_string(),
                prefixes: vec!["dws_".to_string()],
                order: 3,
                allowed_upstream: vec!["DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "ADS".to_string(),
                name: "应用数据层".to_string(),
                prefixes: vec!["ads_".to_string()],
                order: 4,
                allowed_upstream: vec!["DWS".to_string(), "DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(365),
            },
        ],
        domains: vec![
            SubjectDomain {
                code: "trd".to_string(),
                name: "交易域".to_string(),
                prefixes: vec!["trd_".to_string(), "order".to_string()],
                owner: Some("bi-retail-team".to_string()),
            },
            SubjectDomain {
                code: "usr".to_string(),
                name: "会员域".to_string(),
                prefixes: vec!["usr_".to_string(), "member".to_string()],
                owner: Some("crm-data-team".to_string()),
            },
            SubjectDomain {
                code: "shp".to_string(),
                name: "门店域".to_string(),
                prefixes: vec!["shp_".to_string(), "shop".to_string()],
                owner: Some("bi-retail-team".to_string()),
            },
        ],
    }
}

fn demo_lineage_sql() -> &'static str {
    "INSERT INTO dwd_trd_order_detail (order_id, user_id, shop_id, sku_id, status, amount, qty, order_dt)\nSELECT o.order_id, o.user_id, o.shop_id, i.sku_id, o.status, o.amount, i.qty, o.order_dt\nFROM ods_orders o\nJOIN ods_order_items i ON o.order_id = i.order_id\nJOIN dim_sku k ON i.sku_id = k.sku_id\nJOIN dim_shop s ON o.shop_id = s.shop_id;\n\nINSERT INTO dwd_usr_member_profile (user_id, phone, tier, total_orders, total_gmv, first_order_dt, last_order_dt)\nSELECT u.user_id, u.phone, u.tier, COUNT(o.order_id), SUM(o.amount), MIN(o.order_dt), MAX(o.order_dt)\nFROM ods_users u\nLEFT JOIN ods_orders o ON u.user_id = o.user_id\nGROUP BY u.user_id, u.phone, u.tier;\n\nINSERT INTO dws_shp_daily_sales (dt, shop_id, region, order_cnt, buyer_cnt, gmv, net_amount)\nSELECT d.order_dt, d.shop_id, s.region, COUNT(DISTINCT d.order_id), COUNT(DISTINCT d.user_id), SUM(d.amount), SUM(d.amount)\nFROM dwd_trd_order_detail d\nJOIN dim_shop s ON d.shop_id = s.shop_id\nGROUP BY d.order_dt, d.shop_id, s.region;\n\nINSERT INTO ads_gmv_dashboard (dt, region, gmv, aov, order_cnt, coupon_redeem_rate)\nSELECT w.dt, w.region, SUM(w.gmv), SUM(w.gmv) / NULLIF(SUM(w.order_cnt), 0), SUM(w.order_cnt), 0.0\nFROM dws_shp_daily_sales w\nGROUP BY w.dt, w.region;\n\nINSERT INTO ads_member_repurchase (dt, tier, active_members, repurchase_members, repurchase_rate)\nSELECT SUBSTR(p.last_order_dt, 1, 7), p.tier, COUNT(*), SUM(CASE WHEN p.total_orders >= 2 THEN 1 ELSE 0 END), 0.0\nFROM dwd_usr_member_profile p\nGROUP BY SUBSTR(p.last_order_dt, 1, 7), p.tier;\n"
}

fn demo_query_log_jsonl() -> &'static str {
    "{\"sql\":\"SELECT d.order_dt, s.region, SUM(d.amount) FROM dwd_trd_order_detail d JOIN dim_shop s ON d.shop_id = s.shop_id GROUP BY d.order_dt, s.region\",\"calls\":142,\"last_seen\":\"2026-12-30T10:15:00Z\"}\n{\"sql\":\"SELECT o.order_id, i.sku_id, k.category FROM ods_orders o JOIN ods_order_items i ON o.order_id = i.order_id JOIN dim_sku k ON i.sku_id = k.sku_id\",\"calls\":88,\"last_seen\":\"2026-12-30T09:40:00Z\"}\n{\"sql\":\"SELECT u.user_id, o.amount FROM ods_users u JOIN ods_orders o ON u.user_id = o.user_id\",\"calls\":64,\"last_seen\":\"2026-12-29T18:22:00Z\"}\n{\"sql\":\"SELECT dt, region, gmv, aov FROM ads_gmv_dashboard ORDER BY dt DESC LIMIT 30\",\"calls\":120,\"last_seen\":\"2026-12-30T11:05:00Z\"}\n{\"sql\":\"SELECT w.dt, w.shop_id, w.gmv FROM dws_shp_daily_sales w JOIN dim_shop s ON w.shop_id = s.shop_id\",\"calls\":36,\"last_seen\":\"2026-12-28T16:10:00Z\"}\n{\"sql\":\"SELECT user_id, tier, total_gmv FROM dwd_usr_member_profile WHERE total_orders >= 2\",\"calls\":18,\"last_seen\":\"2026-12-27T14:00:00Z\"}\n{\"sql\":\"SELECT status, COUNT(*) FROM ods_coupons GROUP BY status\",\"calls\":4,\"last_seen\":\"2026-12-20T08:00:00Z\"}\n{\"sql\":\"INSERT INTO dwd_trd_order_detail SELECT o.order_id, o.user_id, o.shop_id, i.sku_id, o.status, o.amount, i.qty, o.order_dt FROM ods_orders o JOIN ods_order_items i ON o.order_id = i.order_id\",\"calls\":30,\"last_seen\":\"2026-12-30T02:00:00Z\"}\n{\"sql\":\"INSERT INTO dws_shp_daily_sales SELECT order_dt, shop_id, 'east', COUNT(*), COUNT(DISTINCT user_id), SUM(amount), SUM(amount) FROM dwd_trd_order_detail GROUP BY order_dt, shop_id\",\"calls\":30,\"last_seen\":\"2026-12-30T02:15:00Z\"}\n{\"sql\":\"INSERT INTO ads_gmv_dashboard SELECT dt, region, SUM(gmv), 0, SUM(order_cnt), 0 FROM dws_shp_daily_sales GROUP BY dt, region\",\"calls\":30,\"last_seen\":\"2026-12-30T02:30:00Z\"}\n"
}

fn demo_seed_sql() -> &'static str {
    "CREATE TABLE IF NOT EXISTS ods_orders (order_id TEXT PRIMARY KEY, user_id INTEGER NOT NULL, shop_id INTEGER NOT NULL, status TEXT NOT NULL, amount REAL NOT NULL, discount_amt REAL, order_dt TEXT NOT NULL, created_at TEXT);\nCREATE TABLE IF NOT EXISTS ods_users (user_id INTEGER PRIMARY KEY, username TEXT NOT NULL, phone TEXT, id_card TEXT, email TEXT, address TEXT, tier TEXT NOT NULL, register_dt TEXT NOT NULL);\nCREATE TABLE IF NOT EXISTS ods_order_items (item_id INTEGER PRIMARY KEY, order_id TEXT NOT NULL, sku_id TEXT NOT NULL, qty INTEGER NOT NULL, unit_price REAL NOT NULL, amount REAL NOT NULL);\nCREATE TABLE IF NOT EXISTS ods_coupons (coupon_id TEXT PRIMARY KEY, user_id INTEGER NOT NULL, order_id TEXT, face_value REAL NOT NULL, status TEXT NOT NULL, issued_dt TEXT NOT NULL, redeemed_dt TEXT);\nCREATE TABLE IF NOT EXISTS dim_shop (shop_id INTEGER PRIMARY KEY, shop_name TEXT NOT NULL, region TEXT NOT NULL, city TEXT NOT NULL, shop_type TEXT NOT NULL);\nCREATE TABLE IF NOT EXISTS dim_sku (sku_id TEXT PRIMARY KEY, sku_name TEXT NOT NULL, category TEXT NOT NULL, brand TEXT NOT NULL, cost_price REAL NOT NULL);\nCREATE TABLE IF NOT EXISTS dim_date (dt TEXT PRIMARY KEY, year_num INTEGER NOT NULL, month_num INTEGER NOT NULL, is_weekend INTEGER NOT NULL);\nCREATE TABLE IF NOT EXISTS dwd_trd_order_detail (order_id TEXT, user_id INTEGER, shop_id INTEGER, sku_id TEXT, status TEXT, amount REAL, qty INTEGER, order_dt TEXT);\nCREATE TABLE IF NOT EXISTS dwd_usr_member_profile (user_id INTEGER PRIMARY KEY, phone TEXT, tier TEXT, total_orders INTEGER, total_gmv REAL, first_order_dt TEXT, last_order_dt TEXT);\nCREATE TABLE IF NOT EXISTS dws_shp_daily_sales (dt TEXT, shop_id INTEGER, region TEXT, order_cnt INTEGER, buyer_cnt INTEGER, gmv REAL, net_amount REAL);\nCREATE TABLE IF NOT EXISTS ads_gmv_dashboard (dt TEXT, region TEXT, gmv REAL, aov REAL, order_cnt INTEGER, coupon_redeem_rate REAL);\nCREATE TABLE IF NOT EXISTS ads_member_repurchase (dt TEXT, tier TEXT, active_members INTEGER, repurchase_members INTEGER, repurchase_rate REAL);\nINSERT OR IGNORE INTO dim_shop VALUES (1, '上海静安旗舰店', '华东', '上海', 'direct'), (2, '北京国贸体验店', '华北', '北京', 'direct');\nINSERT OR IGNORE INTO dim_sku VALUES ('SKU001', '精品咖啡豆', '饮品', 'CanonRoast', 45.0), ('SKU002', '手冲滤杯套装', '器具', 'CanonHome', 98.0);\nINSERT OR IGNORE INTO ods_users VALUES (101, 'alice', '13800001111', '310101199001011234', 'alice@example.com', '上海市静安区南京西路1号', 'gold', '2026-01-15'), (102, 'bob', '13900002222', '110101199202025678', 'bob@example.com', '北京市朝阳区建国门外大街1号', 'normal', '2026-03-20');\nINSERT OR IGNORE INTO ods_orders VALUES ('O1001', 101, 1, 'paid', 268.0, 20.0, '2026-12-28', '2026-12-28T09:10:00Z'), ('O1002', 101, 1, 'paid', 158.0, 0.0, '2026-12-30', '2026-12-30T14:20:00Z'), ('O1003', 102, 2, 'paid', 320.0, 30.0, '2026-12-29', '2026-12-29T16:45:00Z');\nINSERT OR IGNORE INTO ods_order_items VALUES (1, 'O1001', 'SKU001', 2, 89.0, 17800.0), (2, 'O1001', 'SKU002', 1, 90.0, 9000.0), (3, 'O1002', 'SKU001', 2, 79.0, 15800.0), (4, 'O1003', 'SKU002', 2, 160.0, 32000.0);\nINSERT OR IGNORE INTO ods_coupons VALUES ('C001', 101, 'O1001', 20.0, 'redeemed', '2026-12-20', '2026-12-28'), ('C002', 102, NULL, 15.0, 'issued', '2026-12-25', NULL);\n"
}

fn demo_queries() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "daily_gmv_by_region",
            "各区域门店日度营收GMV与客单价趋势",
            "SELECT dt, region, gmv, aov, order_cnt\nFROM ads_gmv_dashboard\nORDER BY dt DESC, gmv DESC;",
        ),
        (
            "member_repurchase_overview",
            "各等级会员复购率分析",
            "SELECT dt, tier, active_members, repurchase_members, repurchase_rate\nFROM ads_member_repurchase\nORDER BY dt DESC, tier;",
        ),
        (
            "coupon_redemption_stats",
            "优惠券发放与核销率统计",
            "SELECT status, COUNT(*) AS coupon_cnt, SUM(face_value) AS total_face_value\nFROM ods_coupons\nGROUP BY status;",
        ),
        (
            "shop_category_sales",
            "门店与商品类目销售明细汇总",
            "SELECT s.region, s.shop_name, k.category, SUM(d.amount) AS sales_amount\nFROM dwd_trd_order_detail d\nJOIN dim_shop s ON d.shop_id = s.shop_id\nJOIN dim_sku k ON d.sku_id = k.sku_id\nGROUP BY s.region, s.shop_name, k.category;",
        ),
    ]
}

pub fn init_demo_workspace(target_dir: &Path) -> Result<DemoInitSummary, String> {
    fs::create_dir_all(target_dir)
        .map_err(|err| format!("failed to create demo dir {}: {err}", target_dir.display()))?;
    let paths = ProjectPaths::new(target_dir);
    let catalog = build_demo_catalog();
    let table_count = catalog.tables.len();
    let catalog_table_names: Vec<String> = catalog.tables.iter().map(|t| t.name.clone()).collect();
    let snapshot = ScanSnapshot {
        catalog,
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    let meta = ProjectMeta::new(DriverKind::Sqlite);
    paths
        .save_scan_inputs(&meta, &snapshot, &StoredSqlDocuments::default())
        .map_err(|err| format!("failed to save demo scan inputs: {err}"))?;

    fs::write(target_dir.join("demo_seed.sql"), demo_seed_sql())
        .map_err(|err| format!("failed to write demo_seed.sql: {err}"))?;
    fs::write(paths.annotations_path(), build_demo_annotations())
        .map_err(|err| format!("failed to write annotations.yaml: {err}"))?;

    save_governance(&paths.governance_path(), &build_demo_governance())
        .map_err(|err| format!("failed to write governance.yaml: {err}"))?;

    let dbcanon_dir = target_dir.join(DBCANON_DIR);
    fs::create_dir_all(&dbcanon_dir)
        .map_err(|err| format!("failed to create .dbcanon dir: {err}"))?;
    save_glossary(target_dir, &build_demo_glossary())
        .map_err(|err| format!("failed to save glossary.yaml: {err}"))?;
    let metrics_doc = build_demo_metrics();
    let metric_count = metrics_doc.metrics.len();
    save_metrics(target_dir, &metrics_doc)
        .map_err(|err| format!("failed to save metrics.yaml: {err}"))?;
    save_layers(target_dir, &build_demo_layers())
        .map_err(|err| format!("failed to save layers.yaml: {err}"))?;

    let cleaning_rules = serde_json::json!({
        "version": 1,
        "rules": [
            { "id": "strip_tmp_prefix", "pattern": "^tmp_", "action": "exclude" }
        ]
    });
    fs::write(
        dbcanon_dir.join("lineage-cleaning-rules.json"),
        serde_json::to_string_pretty(&cleaning_rules).unwrap_or_else(|_| "{}".to_string()),
    )
    .map_err(|err| format!("failed to write lineage-cleaning-rules.json: {err}"))?;

    let _ = fs::remove_file(ai_requests_index_path(target_dir));
    submit_request_at(
        target_dir,
        AiRequestInput {
            kind: AiRequestKind::ConflictingMetric,
            priority: AiRequestPriority::High,
            table: "ods_order_items".to_string(),
            column: Some("amount".to_string()),
            question: "ods_orders.amount 单位为元，而 ods_order_items.amount 单位为分，请确认下游 GMV 汇总口径是否已统一为元？".to_string(),
            context: Some("检测到跨表同名字段 amount 存在金额单位冲突".to_string()),
            candidates: vec!["元 (统一除以100)".to_string(), "分 (保持原始整型)".to_string()],
            requested_by: "demo-seed".to_string(),
        },
        "2026-12-30T10:00:00Z",
    )
    .map_err(|err| format!("failed to seed ai request 1: {err}"))?;
    submit_request_at(
        target_dir,
        AiRequestInput {
            kind: AiRequestKind::MaskingDecision,
            priority: AiRequestPriority::Medium,
            table: "ods_users".to_string(),
            column: Some("address".to_string()),
            question: "ods_users.address 疑似包含个人住宅地址(L3)，是否确认启用部分脱敏策略？"
                .to_string(),
            context: Some("自动 PII 扫描命中 address 关键词".to_string()),
            candidates: vec!["confirmed + partial".to_string(), "dismissed".to_string()],
            requested_by: "demo-seed".to_string(),
        },
        "2026-12-30T10:05:00Z",
    )
    .map_err(|err| format!("failed to seed ai request 2: {err}"))?;

    let heat_report =
        analyze_query_log(demo_query_log_jsonl(), Some("jsonl"), &catalog_table_names);
    save_query_heat(target_dir, &heat_report)?;

    let mut graph = analyze_files(&[LineageInputFile::new(
        "retail_dw_etl.sql",
        demo_lineage_sql(),
    )]);
    graph.id = "retail_dw_lineage".to_string();
    save_graph(
        target_dir,
        "Retail DW Lineage (ODS->DWD->DWS->ADS)",
        &mut graph,
    )
    .map_err(|err| format!("failed to save lineage graph: {err}"))?;

    let queries_dir = target_dir.join("queries");
    let saved_meta_dir = queries_dir.join(".saved");
    fs::create_dir_all(&saved_meta_dir)
        .map_err(|err| format!("failed to create queries/.saved dir: {err}"))?;
    let demo_sqls = demo_queries();
    let saved_sql_count = demo_sqls.len();
    let db_path = target_dir.join("demo_warehouse.db");
    let db_path_str = db_path.to_string_lossy().into_owned();
    for (stem, title, sql) in demo_sqls {
        let sql_path = queries_dir.join(format!("{stem}.sql"));
        fs::write(&sql_path, format!("-- {title}\n{sql}\n"))
            .map_err(|err| format!("failed to write {}: {err}", sql_path.display()))?;
        let meta_json = serde_json::json!({
            "path": format!("queries/{stem}.sql"),
            "title": stem,
            "target": {
                "db_type": "sqlite",
                "database": db_path_str,
                "name": "Demo Retail Warehouse"
            },
            "saved_at": "2026-12-30T10:00:00Z"
        });
        fs::write(
            saved_meta_dir.join(format!("{stem}.json")),
            serde_json::to_string_pretty(&meta_json).unwrap_or_else(|_| "{}".to_string()),
        )
        .map_err(|err| format!("failed to write saved sql metadata for {stem}: {err}"))?;
    }

    let patrol = serde_json::json!({
        "enabled": false,
        "interval_hours": 24,
        "retain": 10,
        "git_commit": false
    });
    fs::write(
        target_dir.join("patrol.json"),
        serde_json::to_string_pretty(&patrol).unwrap_or_else(|_| "{}".to_string()),
    )
    .map_err(|err| format!("failed to write patrol.json: {err}"))?;

    let archives_dir = target_dir.join("archives");
    fs::create_dir_all(&archives_dir)
        .map_err(|err| format!("failed to create archives dir: {err}"))?;
    let archives_index = serde_json::json!({
        "version": 1,
        "entries": []
    });
    fs::write(
        archives_dir.join("index.json"),
        serde_json::to_string_pretty(&archives_index).unwrap_or_else(|_| "{}".to_string()),
    )
    .map_err(|err| format!("failed to write archives/index.json: {err}"))?;

    Ok(DemoInitSummary {
        project_root: target_dir.to_string_lossy().into_owned(),
        db_path: db_path_str,
        table_count,
        saved_sql_count,
        lineage_graph_count: 1,
        metric_count,
        open_ai_requests: 2,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden_eval::run_golden_eval;
    use crate::metric_compiler::{compile_metric_from_project, MetricCompileRequest};
    use crate::query_heat::load_query_heat;

    fn temp_demo_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("dbcanon_demo_{tag}_{}_{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn demo_workspace_is_idempotent_and_passes_all_engines() {
        let dir = temp_demo_dir("e2e");
        let first = init_demo_workspace(&dir).unwrap();
        let second = init_demo_workspace(&dir).unwrap();
        assert_eq!(first.table_count, 12);
        assert_eq!(first.saved_sql_count, 4);
        assert_eq!(first.metric_count, 4);
        assert_eq!(first.open_ai_requests, 2);
        assert_eq!(second.table_count, 12);

        let heat = load_query_heat(&dir).expect("query heat should load");
        assert!(heat.zombie_count >= 2);
        assert!(heat.frequent_joins.len() >= 4);

        let compiled = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "repurchase_rate".to_string(),
                dimensions: vec!["tier".to_string()],
                date_from: None,
                date_to: None,
                time_column: None,
                where_clauses: vec![],
                limit: Some(20),
                dialect: None,
            },
        )
        .unwrap();
        assert!(compiled.sql.contains("ads_member_repurchase"));

        let eval = run_golden_eval(&dir).unwrap();
        assert!(eval.total_cases >= 8);
        assert!(
            eval.dbcanon_avg_recall >= eval.baseline_avg_recall,
            "dbcanon recall {} should be >= baseline {}",
            eval.dbcanon_avg_recall,
            eval.baseline_avg_recall
        );
        assert!(eval.governance_readiness_score >= 80);

        let _ = fs::remove_dir_all(&dir);
    }
}

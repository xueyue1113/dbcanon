use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticClass {
    Person,
    Date,
    Code,
    Amount,
    Quantity,
    Status,
    Unit,
    Location,
    Organization,
    Document,
    Goods,
    Party,
    Contact,
    Note,
    Version,
    Rate,
    Name,
    Unknown,
}

impl SemanticClass {
    pub fn is_known(self) -> bool {
        self != SemanticClass::Unknown
    }

    pub fn label(self) -> &'static str {
        match self {
            SemanticClass::Person => "person",
            SemanticClass::Date => "date",
            SemanticClass::Code => "code",
            SemanticClass::Amount => "amount",
            SemanticClass::Quantity => "qty",
            SemanticClass::Status => "flag",
            SemanticClass::Unit => "unit",
            SemanticClass::Location => "loc",
            SemanticClass::Organization => "org",
            SemanticClass::Document => "doc",
            SemanticClass::Goods => "sku",
            SemanticClass::Party => "party",
            SemanticClass::Contact => "contact",
            SemanticClass::Note => "note",
            SemanticClass::Version => "ver",
            SemanticClass::Rate => "rate",
            SemanticClass::Name => "name",
            SemanticClass::Unknown => "unknown",
        }
    }
}

pub fn compatible(left: SemanticClass, right: SemanticClass) -> bool {
    left == right || !left.is_known() || !right.is_known()
}

const SYNONYMS: [(&str, &str); 27] = [
    ("修改", "更新"),
    ("更改", "更新"),
    ("合计", "累计"),
    ("总计", "累计"),
    ("代码", "编码"),
    ("编号", "编码"),
    ("号码", "编码"),
    ("店铺", "门店"),
    ("物料", "商品"),
    ("产品", "商品"),
    ("sku", "商品"),
    ("件数", "数量"),
    ("个数", "数量"),
    ("制单人", "创建人"),
    ("制单", "创建"),
    ("录入人", "创建人"),
    ("经办人", "创建人"),
    ("登记人", "创建人"),
    ("操作人", "创建人"),
    ("省份", "省"),
    ("城市", "市"),
    ("批次号", "批次"),
    ("手机", "电话"),
    ("内码", "编码"),
    ("更改日期", "更新日期"),
    ("销售凭证类型", "单据类型"),
    ("项目号", "行项目"),
];

const PLACEHOLDERS: [&str; 12] = [
    "-", "--", "—", "－", "无", "暂无", "空", "未知", "n/a", "na", "null", "none",
];

pub fn has_han(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4e00}'..='\u{9fa5}').contains(&ch))
}

pub fn has_latin(text: &str) -> bool {
    text.chars().any(|ch| ch.is_ascii_alphabetic())
}

pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if has_han(&ch.to_string()) {
            out.push(ch);
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

pub fn canon(text: &str) -> String {
    let mut value = normalize(text);
    for (from, to) in SYNONYMS {
        if value.contains(from) {
            value = value.replace(from, to);
        }
    }
    value
}

pub fn is_placeholder(comment: &str) -> bool {
    let trimmed = comment.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return true;
    }
    if PLACEHOLDERS.contains(&trimmed.as_str()) {
        return true;
    }
    let normalized = normalize(comment);
    normalized.is_empty() || normalized.chars().all(|ch| ch.is_ascii_digit())
}

pub fn usable_comment(comment: Option<&str>) -> Option<String> {
    let raw = comment?;
    let trimmed = raw.trim();
    if is_placeholder(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

const HEADS: [(&str, SemanticClass); 97] = [
    ("创建人", SemanticClass::Person),
    ("修改人", SemanticClass::Person),
    ("更新人", SemanticClass::Person),
    ("业务员", SemanticClass::Person),
    ("收银员", SemanticClass::Person),
    ("导购", SemanticClass::Person),
    ("审核人", SemanticClass::Person),
    ("负责人", SemanticClass::Person),
    ("联系人", SemanticClass::Person),
    ("领用人", SemanticClass::Person),
    ("制单", SemanticClass::Person),
    ("录入", SemanticClass::Person),
    ("会员卡号", SemanticClass::Code),
    ("流水号", SemanticClass::Code),
    ("凭证号", SemanticClass::Code),
    ("订单号", SemanticClass::Code),
    ("提单号", SemanticClass::Code),
    ("单据号", SemanticClass::Code),
    ("批次号", SemanticClass::Code),
    ("卡号", SemanticClass::Code),
    ("单号", SemanticClass::Code),
    ("号码", SemanticClass::Code),
    ("编号", SemanticClass::Code),
    ("代码", SemanticClass::Code),
    ("编码", SemanticClass::Code),
    ("id", SemanticClass::Code),
    ("项目号", SemanticClass::Code),
    ("行项目", SemanticClass::Code),
    ("名称", SemanticClass::Name),
    ("品名", SemanticClass::Name),
    ("科室", SemanticClass::Organization),
    ("角色", SemanticClass::Status),
    ("数量", SemanticClass::Quantity),
    ("件数", SemanticClass::Quantity),
    ("个数", SemanticClass::Quantity),
    ("天数", SemanticClass::Quantity),
    ("次数", SemanticClass::Quantity),
    ("销量", SemanticClass::Quantity),
    ("金额", SemanticClass::Amount),
    ("单价", SemanticClass::Amount),
    ("总价", SemanticClass::Amount),
    ("费用", SemanticClass::Amount),
    ("净价", SemanticClass::Amount),
    ("余额", SemanticClass::Amount),
    ("积分", SemanticClass::Amount),
    ("价格", SemanticClass::Amount),
    ("销售额", SemanticClass::Amount),
    ("业绩", SemanticClass::Amount),
    ("折扣", SemanticClass::Rate),
    ("比例", SemanticClass::Rate),
    ("率", SemanticClass::Rate),
    ("时间戳", SemanticClass::Date),
    ("日期", SemanticClass::Date),
    ("时间", SemanticClass::Date),
    ("状态", SemanticClass::Status),
    ("类型", SemanticClass::Status),
    ("类别", SemanticClass::Status),
    ("分类", SemanticClass::Status),
    ("标识", SemanticClass::Status),
    ("标志", SemanticClass::Status),
    ("单位", SemanticClass::Unit),
    ("详细地址", SemanticClass::Location),
    ("地址", SemanticClass::Location),
    ("大区", SemanticClass::Location),
    ("城市区", SemanticClass::Location),
    ("区域", SemanticClass::Location),
    ("省份", SemanticClass::Location),
    ("街道", SemanticClass::Location),
    ("城市", SemanticClass::Location),
    ("省", SemanticClass::Location),
    ("市", SemanticClass::Location),
    ("区", SemanticClass::Location),
    ("门店", SemanticClass::Location),
    ("店铺", SemanticClass::Location),
    ("工厂", SemanticClass::Location),
    ("仓库", SemanticClass::Location),
    ("库位", SemanticClass::Location),
    ("部门", SemanticClass::Organization),
    ("公司", SemanticClass::Organization),
    ("组织", SemanticClass::Organization),
    ("集团", SemanticClass::Organization),
    ("岗位", SemanticClass::Organization),
    ("订单", SemanticClass::Document),
    ("单据", SemanticClass::Document),
    ("凭证", SemanticClass::Document),
    ("提单", SemanticClass::Document),
    ("商品", SemanticClass::Goods),
    ("物料", SemanticClass::Goods),
    ("客户", SemanticClass::Party),
    ("会员", SemanticClass::Party),
    ("用户", SemanticClass::Party),
    ("员工", SemanticClass::Party),
    ("电话", SemanticClass::Contact),
    ("手机", SemanticClass::Contact),
    ("邮箱", SemanticClass::Contact),
    ("备注", SemanticClass::Note),
    ("版本", SemanticClass::Version),
];

pub fn head_class(canon_text: &str) -> SemanticClass {
    let mut best: Option<(usize, usize, SemanticClass)> = None;
    for (keyword, class) in HEADS {
        let Some(position) = canon_text.rfind(keyword) else {
            continue;
        };
        let better = match best {
            None => true,
            Some((best_position, best_length, _)) => {
                position > best_position
                    || (position == best_position && keyword.chars().count() > best_length)
            }
        };
        if better {
            best = Some((position, keyword.chars().count(), class));
        }
    }
    best.map(|(_, _, class)| class)
        .unwrap_or(SemanticClass::Unknown)
}

pub fn classify_comment(comment: &str) -> SemanticClass {
    head_class(&canon(comment))
}

const TOKEN_CLASSES: [(&str, SemanticClass); 136] = [
    ("created", SemanticClass::Date),
    ("create", SemanticClass::Date),
    ("ctime", SemanticClass::Date),
    ("cjsj", SemanticClass::Date),
    ("updated", SemanticClass::Date),
    ("update", SemanticClass::Date),
    ("utime", SemanticClass::Date),
    ("gxsj", SemanticClass::Date),
    ("time", SemanticClass::Date),
    ("date", SemanticClass::Date),
    ("dt", SemanticClass::Date),
    ("ts", SemanticClass::Date),
    ("timestamp", SemanticClass::Date),
    ("sj", SemanticClass::Date),
    ("rq", SemanticClass::Date),
    ("day", SemanticClass::Date),
    ("chngd", SemanticClass::Date),
    ("changed", SemanticClass::Date),
    ("aedtm", SemanticClass::Date),
    ("ersda", SemanticClass::Date),
    ("laeda", SemanticClass::Date),
    ("begda", SemanticClass::Date),
    ("endda", SemanticClass::Date),
    ("budat", SemanticClass::Date),
    ("erdat", SemanticClass::Date),
    ("cpudt", SemanticClass::Date),
    ("createdby", SemanticClass::Person),
    ("creator", SemanticClass::Person),
    ("author", SemanticClass::Person),
    ("operator", SemanticClass::Person),
    ("enteredby", SemanticClass::Person),
    ("ernam", SemanticClass::Person),
    ("upnam", SemanticClass::Person),
    ("pernr", SemanticClass::Person),
    ("id", SemanticClass::Code),
    ("code", SemanticClass::Code),
    ("no", SemanticClass::Code),
    ("num", SemanticClass::Code),
    ("number", SemanticClass::Code),
    ("key", SemanticClass::Code),
    ("seq", SemanticClass::Code),
    ("sn", SemanticClass::Code),
    ("bh", SemanticClass::Code),
    ("xh", SemanticClass::Code),
    ("bianhao", SemanticClass::Code),
    ("mandt", SemanticClass::Code),
    ("bukrs", SemanticClass::Code),
    ("matnr", SemanticClass::Code),
    ("kunnr", SemanticClass::Code),
    ("lifnr", SemanticClass::Code),
    ("vbeln", SemanticClass::Code),
    ("ebeln", SemanticClass::Code),
    ("belnr", SemanticClass::Code),
    ("posnr", SemanticClass::Code),
    ("buzei", SemanticClass::Code),
    ("werks", SemanticClass::Code),
    ("prctr", SemanticClass::Code),
    ("kostl", SemanticClass::Code),
    ("gjahr", SemanticClass::Code),
    ("amt", SemanticClass::Amount),
    ("amount", SemanticClass::Amount),
    ("je", SemanticClass::Amount),
    ("money", SemanticClass::Amount),
    ("fee", SemanticClass::Amount),
    ("price", SemanticClass::Amount),
    ("total", SemanticClass::Amount),
    ("dmbtr", SemanticClass::Amount),
    ("wrbtr", SemanticClass::Amount),
    ("qty", SemanticClass::Quantity),
    ("cnt", SemanticClass::Quantity),
    ("count", SemanticClass::Quantity),
    ("menge", SemanticClass::Quantity),
    ("status", SemanticClass::Status),
    ("state", SemanticClass::Status),
    ("flag", SemanticClass::Status),
    ("zt", SemanticClass::Status),
    ("zhuangtai", SemanticClass::Status),
    ("is", SemanticClass::Status),
    ("dept", SemanticClass::Organization),
    ("org", SemanticClass::Organization),
    ("company", SemanticClass::Organization),
    ("corp", SemanticClass::Organization),
    ("division", SemanticClass::Organization),
    ("shop", SemanticClass::Location),
    ("store", SemanticClass::Location),
    ("plant", SemanticClass::Location),
    ("warehouse", SemanticClass::Location),
    ("addr", SemanticClass::Location),
    ("city", SemanticClass::Location),
    ("province", SemanticClass::Location),
    ("region", SemanticClass::Location),
    ("ort01", SemanticClass::Location),
    ("name", SemanticClass::Name),
    ("mc", SemanticClass::Name),
    ("mingcheng", SemanticClass::Name),
    ("title", SemanticClass::Name),
    ("label", SemanticClass::Name),
    ("rate", SemanticClass::Rate),
    ("ratio", SemanticClass::Rate),
    ("pct", SemanticClass::Rate),
    ("unit", SemanticClass::Unit),
    ("uom", SemanticClass::Unit),
    ("tel", SemanticClass::Contact),
    ("phone", SemanticClass::Contact),
    ("mobile", SemanticClass::Contact),
    ("email", SemanticClass::Contact),
    ("mail", SemanticClass::Contact),
    ("order", SemanticClass::Document),
    ("doc", SemanticClass::Document),
    ("bill", SemanticClass::Document),
    ("voucher", SemanticClass::Document),
    ("contract", SemanticClass::Document),
    ("sku", SemanticClass::Goods),
    ("item", SemanticClass::Goods),
    ("material", SemanticClass::Goods),
    ("product", SemanticClass::Goods),
    ("goods", SemanticClass::Goods),
    ("cust", SemanticClass::Party),
    ("customer", SemanticClass::Party),
    ("client", SemanticClass::Party),
    ("member", SemanticClass::Party),
    ("user", SemanticClass::Party),
    ("usr", SemanticClass::Party),
    ("supplier", SemanticClass::Party),
    ("vendor", SemanticClass::Party),
    ("kh", SemanticClass::Party),
    ("remark", SemanticClass::Note),
    ("note", SemanticClass::Note),
    ("memo", SemanticClass::Note),
    ("comment", SemanticClass::Note),
    ("desc", SemanticClass::Note),
    ("description", SemanticClass::Note),
    ("bz", SemanticClass::Note),
    ("version", SemanticClass::Version),
    ("ver", SemanticClass::Version),
    ("rev", SemanticClass::Version),
];

pub fn split_name(name: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            let upper = ch.is_ascii_uppercase();
            if !current.is_empty() && upper && previous_lower {
                tokens.push(std::mem::take(&mut current).to_ascii_lowercase());
            }
            current.push(ch);
            previous_lower = ch.is_ascii_lowercase();
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current).to_ascii_lowercase());
            previous_lower = false;
        }
    }
    if !current.is_empty() {
        tokens.push(current.to_ascii_lowercase());
    }
    tokens
}

const PHRASE_CLASSES: [(&str, SemanticClass); 10] = [
    ("createdby", SemanticClass::Person),
    ("enteredby", SemanticClass::Person),
    ("updatedby", SemanticClass::Person),
    ("modifiedby", SemanticClass::Person),
    ("createuser", SemanticClass::Person),
    ("createuserid", SemanticClass::Person),
    ("updateuser", SemanticClass::Person),
    ("createdname", SemanticClass::Person),
    ("operatorname", SemanticClass::Person),
    ("creator", SemanticClass::Person),
];

pub fn classify_tokens(column: &str) -> SemanticClass {
    let normalized = normalize(column);
    for (phrase, class) in PHRASE_CLASSES {
        if normalized == phrase {
            return class;
        }
    }
    let tokens = split_name(column);
    let mut class = SemanticClass::Unknown;
    for token in tokens {
        for (key, mapped) in TOKEN_CLASSES {
            if token == key {
                class = mapped;
                break;
            }
        }
    }
    class
}

pub fn field_class(comment: Option<&str>, column: &str) -> SemanticClass {
    if let Some(text) = usable_comment(comment) {
        let class = classify_comment(&text);
        if class.is_known() {
            return class;
        }
    }
    classify_tokens(column)
}

#[derive(Debug, Clone, Copy)]
pub struct GlossaryEntry {
    pub key: &'static str,
    pub zh: &'static str,
    pub verified: bool,
}

const GLOSSARY: [GlossaryEntry; 76] = [
    GlossaryEntry {
        key: "client",
        zh: "客户端",
        verified: true,
    },
    GlossaryEntry {
        key: "item",
        zh: "行项目",
        verified: true,
    },
    GlossaryEntry {
        key: "chngd",
        zh: "更新日期",
        verified: true,
    },
    GlossaryEntry {
        key: "material",
        zh: "物料编码",
        verified: true,
    },
    GlossaryEntry {
        key: "plant",
        zh: "工厂",
        verified: true,
    },
    GlossaryEntry {
        key: "cocode",
        zh: "公司编码",
        verified: true,
    },
    GlossaryEntry {
        key: "costctr",
        zh: "成本中心",
        verified: true,
    },
    GlossaryEntry {
        key: "quantity",
        zh: "数量",
        verified: true,
    },
    GlossaryEntry {
        key: "city",
        zh: "市",
        verified: true,
    },
    GlossaryEntry {
        key: "enddate",
        zh: "结束日期",
        verified: true,
    },
    GlossaryEntry {
        key: "profitctr",
        zh: "利润中心",
        verified: true,
    },
    GlossaryEntry {
        key: "changedon",
        zh: "更新日期",
        verified: true,
    },
    GlossaryEntry {
        key: "address",
        zh: "地址",
        verified: true,
    },
    GlossaryEntry {
        key: "batch",
        zh: "批次",
        verified: true,
    },
    GlossaryEntry {
        key: "birthdate",
        zh: "出生日期",
        verified: true,
    },
    GlossaryEntry {
        key: "condtype",
        zh: "条件类型",
        verified: true,
    },
    GlossaryEntry {
        key: "condrecno",
        zh: "条件记录编码",
        verified: true,
    },
    GlossaryEntry {
        key: "salesorg",
        zh: "销售组织",
        verified: true,
    },
    GlossaryEntry {
        key: "eegroup",
        zh: "员工组",
        verified: true,
    },
    GlossaryEntry {
        key: "eesubgrp",
        zh: "员工子组",
        verified: true,
    },
    GlossaryEntry {
        key: "created",
        zh: "创建日期",
        verified: true,
    },
    GlossaryEntry {
        key: "createdby",
        zh: "创建人",
        verified: true,
    },
    GlossaryEntry {
        key: "enteredby",
        zh: "创建人",
        verified: true,
    },
    GlossaryEntry {
        key: "paytterms",
        zh: "付款条件",
        verified: true,
    },
    GlossaryEntry {
        key: "costelem",
        zh: "成本要素",
        verified: true,
    },
    GlossaryEntry {
        key: "industry",
        zh: "行业",
        verified: true,
    },
    GlossaryEntry {
        key: "itemno",
        zh: "行项目",
        verified: true,
    },
    GlossaryEntry {
        key: "sku",
        zh: "商品编码",
        verified: true,
    },
    GlossaryEntry {
        key: "skucode",
        zh: "商品编码",
        verified: true,
    },
    GlossaryEntry {
        key: "skuid",
        zh: "商品编码",
        verified: true,
    },
    GlossaryEntry {
        key: "position",
        zh: "岗位",
        verified: true,
    },
    GlossaryEntry {
        key: "ordertype",
        zh: "单据类型",
        verified: true,
    },
    GlossaryEntry {
        key: "salesdocty",
        zh: "单据类型",
        verified: true,
    },
    GlossaryEntry {
        key: "tel",
        zh: "电话",
        verified: true,
    },
    GlossaryEntry {
        key: "division",
        zh: "产品组",
        verified: true,
    },
    GlossaryEntry {
        key: "segment",
        zh: "分段",
        verified: true,
    },
    GlossaryEntry {
        key: "ptnrsegm",
        zh: "伙伴分段",
        verified: true,
    },
    GlossaryEntry {
        key: "level",
        zh: "层次",
        verified: true,
    },
    GlossaryEntry {
        key: "applicat",
        zh: "应用程序",
        verified: true,
    },
    GlossaryEntry {
        key: "settlece",
        zh: "成本要素",
        verified: true,
    },
    GlossaryEntry {
        key: "salesgrp",
        zh: "销售组",
        verified: true,
    },
    GlossaryEntry {
        key: "shpgcond",
        zh: "装运条件",
        verified: true,
    },
    GlossaryEntry {
        key: "loadinggrp",
        zh: "装载组",
        verified: true,
    },
    GlossaryEntry {
        key: "propshippt",
        zh: "装运点",
        verified: true,
    },
    GlossaryEntry {
        key: "message",
        zh: "消息",
        verified: true,
    },
    GlossaryEntry {
        key: "unionid",
        zh: "微信unionid",
        verified: true,
    },
    GlossaryEntry {
        key: "day1",
        zh: "现金提示付款折扣天数",
        verified: true,
    },
    GlossaryEntry {
        key: "day2",
        zh: "现金提示付款折扣天数",
        verified: true,
    },
    GlossaryEntry {
        key: "daysnet",
        zh: "现金提示付款折扣天数",
        verified: true,
    },
    GlossaryEntry {
        key: "settlitmno",
        zh: "结算项编码",
        verified: true,
    },
    GlossaryEntry {
        key: "bukrs",
        zh: "公司代码",
        verified: false,
    },
    GlossaryEntry {
        key: "werks",
        zh: "工厂",
        verified: false,
    },
    GlossaryEntry {
        key: "matnr",
        zh: "物料编码",
        verified: false,
    },
    GlossaryEntry {
        key: "kunnr",
        zh: "客户编码",
        verified: false,
    },
    GlossaryEntry {
        key: "lifnr",
        zh: "供应商编码",
        verified: false,
    },
    GlossaryEntry {
        key: "vbeln",
        zh: "销售凭证编码",
        verified: false,
    },
    GlossaryEntry {
        key: "ebeln",
        zh: "采购凭证编码",
        verified: false,
    },
    GlossaryEntry {
        key: "ebelp",
        zh: "采购凭证行项目",
        verified: false,
    },
    GlossaryEntry {
        key: "belnr",
        zh: "凭证编码",
        verified: false,
    },
    GlossaryEntry {
        key: "gjahr",
        zh: "会计年度",
        verified: false,
    },
    GlossaryEntry {
        key: "buzei",
        zh: "行项目",
        verified: false,
    },
    GlossaryEntry {
        key: "bwart",
        zh: "移动类型",
        verified: false,
    },
    GlossaryEntry {
        key: "menge",
        zh: "数量",
        verified: false,
    },
    GlossaryEntry {
        key: "dmbtr",
        zh: "金额",
        verified: false,
    },
    GlossaryEntry {
        key: "wrbtr",
        zh: "金额",
        verified: false,
    },
    GlossaryEntry {
        key: "waers",
        zh: "货币编码",
        verified: false,
    },
    GlossaryEntry {
        key: "prctr",
        zh: "利润中心",
        verified: false,
    },
    GlossaryEntry {
        key: "kostl",
        zh: "成本中心",
        verified: false,
    },
    GlossaryEntry {
        key: "begda",
        zh: "开始日期",
        verified: false,
    },
    GlossaryEntry {
        key: "endda",
        zh: "结束日期",
        verified: false,
    },
    GlossaryEntry {
        key: "aedtm",
        zh: "更新日期",
        verified: false,
    },
    GlossaryEntry {
        key: "laeda",
        zh: "更新日期",
        verified: false,
    },
    GlossaryEntry {
        key: "ort01",
        zh: "城市",
        verified: false,
    },
    GlossaryEntry {
        key: "pstlz",
        zh: "邮政编码",
        verified: false,
    },
    GlossaryEntry {
        key: "land1",
        zh: "国家编码",
        verified: false,
    },
    GlossaryEntry {
        key: "regio",
        zh: "省份",
        verified: false,
    },
];

pub fn translate(english: &str) -> Option<GlossaryEntry> {
    let key = normalize(english);
    GLOSSARY.iter().copied().find(|entry| entry.key == key)
}
pub fn is_verified_translation_pair(left: &str, right: &str) -> bool {
    let left_key = normalize(left);
    let right_key = normalize(right);
    if left_key.is_empty() || right_key.is_empty() || left_key == right_key {
        return false;
    }
    if let Some(entry) = translate(&left_key) {
        if entry.verified && canon(entry.zh) == canon(&right_key) {
            return true;
        }
    }
    if let Some(entry) = translate(&right_key) {
        if entry.verified && canon(entry.zh) == canon(&left_key) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_class_matches_last_head_noun() {
        assert_eq!(classify_comment("创建人"), SemanticClass::Person);
        assert_eq!(classify_comment("记录创建日期"), SemanticClass::Date);
        assert_eq!(classify_comment("门店编码"), SemanticClass::Code);
        assert_eq!(classify_comment("销售金额业绩"), SemanticClass::Amount);
        assert_eq!(classify_comment("盘点部门"), SemanticClass::Organization);
        assert_eq!(classify_comment("详细地址2"), SemanticClass::Location);
    }

    #[test]
    fn canon_collapses_synonyms() {
        assert_eq!(canon("门店编码"), canon("店铺代码"));
        assert_eq!(canon("修改时间"), canon("更新时间"));
        assert_eq!(canon("制单人"), canon("创建人"));
    }

    #[test]
    fn classes_crossing_families_are_incompatible() {
        assert!(!compatible(SemanticClass::Person, SemanticClass::Date));
        assert!(!compatible(SemanticClass::Code, SemanticClass::Amount));
        assert!(compatible(SemanticClass::Person, SemanticClass::Person));
        assert!(compatible(SemanticClass::Person, SemanticClass::Unknown));
    }

    #[test]
    fn tokens_classify_when_comment_missing() {
        assert_eq!(field_class(None, "create_time"), SemanticClass::Date);
        assert_eq!(field_class(None, "created_by"), SemanticClass::Person);
        assert_eq!(field_class(None, "shop_code"), SemanticClass::Code);
        assert_eq!(field_class(None, "zsyzk"), SemanticClass::Unknown);
    }

    #[test]
    fn placeholders_are_not_semantics() {
        assert!(usable_comment(Some("-")).is_none());
        assert!(usable_comment(Some("  ")).is_none());
        assert!(usable_comment(Some("0")).is_none());
        assert_eq!(
            usable_comment(Some(" 门店编码 ")).as_deref(),
            Some("门店编码")
        );
    }

    #[test]
    fn glossary_translates_verified_and_extended() {
        assert_eq!(translate("CoCode").map(|entry| entry.zh), Some("公司编码"));
        assert!(translate("CoCode").unwrap().verified);
        assert_eq!(translate("BUKRS").map(|entry| entry.zh), Some("公司代码"));
        assert!(!translate("BUKRS").unwrap().verified);
        assert!(translate("Hist.").is_none());
    }

    #[test]
    fn verified_translation_pair_is_symmetric() {
        assert!(is_verified_translation_pair("Client", "客户端"));
        assert!(is_verified_translation_pair("客户端", "Client"));
        assert!(is_verified_translation_pair(
            "Day 1",
            "现金(提示付款)折扣天数"
        ));
        assert!(is_verified_translation_pair("Sales org.", "销售组织"));
    }

    #[test]
    fn unverified_or_unrelated_comments_are_not_a_pair() {
        assert!(!is_verified_translation_pair("BUKRS", "公司代码"));
        assert!(!is_verified_translation_pair("WERKS", "工厂"));
        assert!(!is_verified_translation_pair("Client", "集团"));
        assert!(!is_verified_translation_pair("Client", "client"));
        assert!(!is_verified_translation_pair("", "客户端"));
    }
    #[test]
    fn canon_synonyms_connect_verified_glossary_entries() {
        assert!(is_verified_translation_pair("Changed on", "更改日期"));
        assert!(is_verified_translation_pair("Order Type", "销售凭证类型"));
        assert!(is_verified_translation_pair("SalesDocTy", "销售凭证类型"));
        assert!(is_verified_translation_pair("Item No.", "项目号"));
        assert!(is_verified_translation_pair("Item", "项目号"));
    }

    #[test]
    fn canon_synonyms_do_not_widen_beyond_the_listed_pairs() {
        assert!(!is_verified_translation_pair("Item", "交货项目"));
        assert!(!is_verified_translation_pair("Item", "销售凭证项目"));
        assert!(!is_verified_translation_pair("Item", "行项目号"));
        assert!(!is_verified_translation_pair("Order Type", "销售凭证"));
    }

    #[test]
    fn canon_keeps_the_three_new_synonyms() {
        assert_eq!(canon("更改日期"), canon("更新日期"));
        assert_eq!(canon("销售凭证类型"), canon("单据类型"));
        assert_eq!(canon("项目号"), canon("行项目"));
    }
}

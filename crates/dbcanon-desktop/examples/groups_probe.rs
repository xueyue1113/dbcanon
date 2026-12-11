use dbcanon_desktop::registry_query::{RegistryIndex, ViewContext};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).expect("registry.json path");
    let text = std::fs::read_to_string(path)?;
    let doc: dbcanon_export::registry::RegistryDocument = serde_json::from_str(&text)?;
    let index = RegistryIndex::build(std::sync::Arc::new(doc));
    let context = ViewContext {
        deferred: &[],
        lang: "zh",
    };
    let facets = index.group_facets();
    println!(
        "facets all={}/{} conflict={}/{} prefill={}/{} suggest={}/{} none={}/{} confirmed={}/{}",
        facets.all_groups,
        facets.all_fields,
        facets.conflict_groups,
        facets.conflict_fields,
        facets.prefill_groups,
        facets.prefill_fields,
        facets.suggest_groups,
        facets.suggest_fields,
        facets.none_groups,
        facets.none_fields,
        facets.confirmed_groups,
        facets.confirmed_fields
    );
    for q in ["会员编码", "MANDT", "total_coupon_num", "创建时间"] {
        let page = index.page("groups", q, "", 0, 50, context);
        let names: Vec<String> = page
            .rows
            .iter()
            .filter_map(|r| r.name.clone())
            .take(3)
            .collect();
        println!("q={} matched={} first={:?}", q, page.matched, names);
    }
    for name in ["id", "ID"] {
        if let Some(row) = index
            .page("groups", name, "", 0, 500, context)
            .rows
            .iter()
            .find(|r| r.name.as_deref() == Some(name))
        {
            println!(
                "row {} status={} tables={} fields={} meanings={} forms={} comment_forms={}",
                row.name.as_deref().unwrap_or("#"),
                row.status.as_deref().unwrap_or("#"),
                row.table_count.unwrap_or(0),
                row.field_count.unwrap_or(0),
                row.meanings.unwrap_or(0),
                row.meaning_forms.as_ref().map(|f| f.len()).unwrap_or(0),
                row.comment_forms.unwrap_or(0)
            );
        }
    }
    Ok(())
}

use dbcanon_desktop::registry_query::RegistryIndex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).expect("registry.json path");
    let text = std::fs::read_to_string(path)?;
    let doc: dbcanon_export::registry::RegistryDocument = serde_json::from_str(&text)?;
    let index = RegistryIndex::build(doc);
    let facets = index.group_facets();
    println!(
        "facets all={}/{} conflict={}/{} prefill={}/{} propagate={}/{} single={}/{} none={}/{} confirmed={}/{}",
        facets.all_groups,
        facets.all_fields,
        facets.conflict_groups,
        facets.conflict_fields,
        facets.prefill_groups,
        facets.prefill_fields,
        facets.propagate_groups,
        facets.propagate_fields,
        facets.single_groups,
        facets.single_fields,
        facets.none_groups,
        facets.none_fields,
        facets.confirmed_groups,
        facets.confirmed_fields
    );
    for q in ["会员编码", "MANDT", "total_coupon_num", "创建时间"] {
        let page = index.page("groups", q, 0, 50, &[], "zh");
        let names: Vec<String> = page
            .rows
            .iter()
            .filter_map(|r| r.name.clone())
            .take(3)
            .collect();
        println!("q={} matched={} first={:?}", q, page.matched, names);
    }
    Ok(())
}

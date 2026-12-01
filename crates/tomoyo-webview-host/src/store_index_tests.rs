use super::*;

#[test]
fn indexes_10k_sharded_catalog_and_paginates_cleanly() {
    let dir = std::env::temp_dir().join(format!("tomoyo_10k_store_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let plugins: Vec<serde_json::Value> = (0..10_000)
        .map(|i| {
            serde_json::json!({
                "id": format!("community.plugin.{i}"),
                "name": format!("Community Plugin #{i}"),
                "version": "1.0.0",
                "description": if i % 200 == 0 { "Markdown quiet helper" } else { "General utility tool" },
                "author": "Community", "license": "MIT",
                "runtime_kind": if i % 3 == 0 { "wasm" } else { "stdio_jsonrpc" },
                "category": if i % 200 == 0 { "docs" } else { "productivity" },
                "display_mode": if i % 2 == 0 { "inline" } else { "window" },
                "keywords": ["tool", format!("k{i}")],
                "permissions": ["clipboard"],
                "source": format!("plugins/community-{i}"),
                "sha256": "0".repeat(64)
            })
        })
        .collect();
    let shard_path = dir.join("shard_docs.json");
    std::fs::write(&shard_path, serde_json::json!({ "schema_version": 2, "name": "shard", "plugins": plugins }).to_string()).unwrap();

    let index_path = dir.join("index.json");
    std::fs::write(&index_path, serde_json::json!({
        "schema_version": 2, "name": "10K Benchmark Index", "total_count": 10000,
        "shards": [{ "id": "all", "category": "productivity", "source": shard_path.to_string_lossy() }],
        "plugins": []
    }).to_string()).unwrap();

    invalidate_catalog_cache();
    let started = std::time::Instant::now();
    let out_raw = query_store_page_json(&StoreQuery {
        sources: vec![index_path.to_string_lossy().into_owned()],
        query: "quiet".into(), category: "docs".into(), page: 2, page_size: 24, force_refresh: true,
        ..Default::default()
    });
    assert!(started.elapsed().as_millis() < 2_500);
    let v: serde_json::Value = serde_json::from_str(&out_raw).unwrap();
    assert_eq!(v["catalog_total"].as_u64(), Some(10_000));
    assert_eq!(v["total"].as_u64(), Some(50));
    assert_eq!(v["total_pages"].as_u64(), Some(3));
    assert_eq!(v["page"].as_u64(), Some(2));
    assert_eq!(v["items"].as_array().unwrap().len(), 24);
    assert_eq!(v["items"][0]["platform_compatible"].as_bool(), Some(true));
    let detail_raw = query_plugin_detail_json("community.plugin.200", &[index_path.to_string_lossy().into_owned()]);
    let dv: serde_json::Value = serde_json::from_str(&detail_raw).unwrap();
    assert_eq!(dv["event"], "plugin_detail");
    assert_eq!(dv["ok"], true);
    assert_eq!(dv["detail"]["id"], "community.plugin.200");
    assert_eq!(dv["detail"]["permissions"][0], "clipboard");

    let plat_index = dir.join("plat.json");
    std::fs::write(&plat_index, serde_json::json!({
        "schema_version": 2, "name": "Platform Matrix",
        "plugins": [{
            "id": "dev.tomoyo.only-other", "name": "Other OS Tool", "version": "1.0.0",
            "description": "Not for current OS", "author": "Community", "license": "MIT",
            "runtime_kind": "stdio_jsonrpc",
            "platforms": { "plan9-riscv64": { "source": "https://example.com/p9.zip", "sha256": "a".repeat(64) } }
        }]
    }).to_string()).unwrap();
    let plat_raw = query_store_page_json(&StoreQuery {
        sources: vec![plat_index.to_string_lossy().into_owned()], page: 1, page_size: 12, force_refresh: true,
        ..Default::default()
    });
    let pv: serde_json::Value = serde_json::from_str(&plat_raw).unwrap();
    assert_eq!(pv["items"][0]["platform_compatible"].as_bool(), Some(false));
    assert_eq!(pv["items"][0]["source"].as_str(), Some(""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolves_remote_shard_url_without_duplicate_prefix() {
    let base = "https://raw.githubusercontent.com/q871958549/Tomoyo/main/registry/index.json";
    assert_eq!(
        resolve_shard_source(base, "registry/shards/examples.json"),
        "https://raw.githubusercontent.com/q871958549/Tomoyo/main/registry/shards/examples.json"
    );
    assert_eq!(
        resolve_shard_source(base, "shards/official.json"),
        "https://raw.githubusercontent.com/q871958549/Tomoyo/main/registry/shards/official.json"
    );
}

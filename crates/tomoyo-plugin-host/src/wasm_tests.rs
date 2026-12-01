use super::*;

#[test]
fn wasm_fuel_meter_traps_infinite_loop() {
    let wat = r#"
    (module
        (memory (export "memory") 1)
        (func (export "tomoyo_alloc") (param i32) (result i32) (i32.const 1024))
        (func (export "tomoyo_query") (param i32 i32) (result i64)
            (loop $inf (br $inf))
            (i64.const 0)
        )
    )
    "#;
    let mut plug = LiveWasmPlugin::from_bytes("test.loop", wat.as_bytes(), vec![], 4, 50_000)
        .expect("valid wat");
    let err = plug
        .query(&QueryContext::new("loop", 1, 5))
        .expect_err("infinite loop must trap on fuel exhaustion");
    assert!(
        err.to_string().to_lowercase().contains("fuel")
            || err.to_string().to_lowercase().contains("trap"),
        "unexpected error: {err}"
    );
}

#[test]
fn wasm_capability_denies_fs_read_without_permission() {
    let wat = r#"
    (module
        (import "tomoyo_host" "host_read_file" (func $read (param i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{\"items\":[]}")
        (func (export "tomoyo_alloc") (param i32) (result i32) (i32.const 512))
        (func (export "tomoyo_query") (param i32 i32) (result i64)
            ;; Attempt unauthorized read; if it returns -1 (denied), return valid empty JSON at (0, 12).
            (if (i32.eq (call $read (i32.const 512) (i32.const 4) (i32.const 1024) (i32.const 64)) (i32.const -1))
                (then (return (i64.const 12)))
            )
            (unreachable)
        )
    )
    "#;
    let mut plug = LiveWasmPlugin::from_bytes("test.cap", wat.as_bytes(), vec![], 4, 200_000)
        .expect("valid wat");
    let resp = plug
        .query(&QueryContext::new("cap", 1, 5))
        .expect("permission denial must return -1 safely");
    assert!(resp.items.is_empty());
}

#[test]
fn wasm_abi_v2_kv_is_scoped_and_persisted_per_plugin() {
    let id_a = format!("test.kv.a.{}", std::process::id());
    let id_b = format!("test.kv.b.{}", std::process::id());
    crate::wasm_kv::kv_clear_for_test(&id_a);
    crate::wasm_kv::kv_clear_for_test(&id_b);

    let wat_write_read = r#"
    (module
        (import "tomoyo_host" "host_kv_set" (func $set (param i32 i32 i32 i32) (result i32)))
        (import "tomoyo_host" "host_kv_get" (func $get (param i32 i32 i32 i32) (result i32)))
        (import "tomoyo_host" "host_now_ms" (func $now_ms (result i64)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{\"items\":[]}")
        (data (i32.const 64) "count")
        (data (i32.const 80) "42")
        (func (export "tomoyo_alloc") (param i32) (result i32) (i32.const 512))
        (func (export "tomoyo_query") (param i32 i32) (result i64)
            (if (i64.le_s (call $now_ms) (i64.const 0)) (then (unreachable)))
            (if (i32.ne (call $set (i32.const 64) (i32.const 5) (i32.const 80) (i32.const 2)) (i32.const 0))
                (then (unreachable)))
            (if (i32.ne (call $get (i32.const 64) (i32.const 5) (i32.const 128) (i32.const 32)) (i32.const 2))
                (then (unreachable)))
            (i64.const 12)
        )
    )
    "#;
    let mut plug_a = LiveWasmPlugin::from_bytes(&id_a, wat_write_read.as_bytes(), vec![], 4, 200_000).unwrap();
    assert!(plug_a.query(&QueryContext::new("kv", 1, 5)).unwrap().items.is_empty());

    let wat_read_isolated = r#"
    (module
        (import "tomoyo_host" "host_kv_get" (func $get (param i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{\"items\":[]}")
        (data (i32.const 64) "count")
        (func (export "tomoyo_alloc") (param i32) (result i32) (i32.const 512))
        (func (export "tomoyo_query") (param i32 i32) (result i64)
            (if (i32.ne (call $get (i32.const 64) (i32.const 5) (i32.const 128) (i32.const 32)) (i32.const -1))
                (then (unreachable)))
            (i64.const 12)
        )
    )
    "#;
    let mut plug_b = LiveWasmPlugin::from_bytes(&id_b, wat_read_isolated.as_bytes(), vec![], 4, 200_000).unwrap();
    assert!(plug_b.query(&QueryContext::new("kv", 1, 5)).unwrap().items.is_empty());

    crate::wasm_kv::kv_clear_for_test(&id_a);
    crate::wasm_kv::kv_clear_for_test(&id_b);
}

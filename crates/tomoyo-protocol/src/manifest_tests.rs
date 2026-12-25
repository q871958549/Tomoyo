use super::*;

#[test]
fn parses_valid_manifests_all_runtimes() {
    let stdio = r#"
id = "dev.tomoyo.hello"
name = "Hello Plugin"
version = "0.1.0"
[runtime]
kind = "stdio_jsonrpc"
command = "python"
args = ["main.py"]
[triggers]
keywords = ["hi"]
"#;
    assert_eq!(PluginManifest::from_toml_str(stdio).unwrap().runtime.kind_badge(), "STDIO");

    let wasm = r#"
id = "dev.tomoyo.wasm"
name = "Wasm Demo"
version = "0.1.0"
permissions = ["clipboard"]
[runtime]
kind = "wasm"
module = "plugin.wasm"
[triggers]
keywords = ["jwt"]
"#;
    let m = PluginManifest::from_toml_str(wasm).unwrap();
    assert_eq!(m.runtime.kind_badge(), "WASM");
    assert!(m.has_permission(Permission::Clipboard));
    assert!(!m.has_permission(Permission::FilesystemRead));

    let web = r#"
id = "dev.tomoyo.json"
name = "JSON Inspector"
version = "0.1.0"
[runtime]
kind = "webview"
entry = "index.html"
utools_compat = true
[triggers]
keywords = ["json"]
"#;
    let m = PluginManifest::from_toml_str(web).unwrap();
    assert_eq!(m.runtime.kind_badge(), "WEBVIEW");
    assert!(m.has_ui());
}

//! Native macOS (`Tomoyo.app/Contents/MacOS/tomoyo`) launcher executable.
//!
//! Pairs Tomoyo's shared Rust microkernel (`QueryRouter`, built-in providers, and
//! `PluginHost` WASM/STDIO sandbox) with native AppKit `NSPanel`, CoreGraphics/CoreText
//! frame rendering, menu-bar `NSStatusItem`, and Carbon global shortcuts.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tomoyo_core::{
    data_dir, init_uptime_clock, ExternalPluginBridge, FrecencyStore, Provider, QueryRouter,
    TomoyoConfig, UpdateManager, CURRENT_VERSION,
};
use tomoyo_plugin_host::{default_plugin_dirs, PluginHost};
use tomoyo_providers::{
    AppsProvider, CalcProvider, EverythingProvider, FlowsProvider, KnowledgeHubProvider,
    McpProvider, ProcessProvider, ScriptCommandsProvider, SnippetsProvider, SystemProvider,
    WebSearchProvider,
};
use tomoyo_ui_macos::{
    macos_app_init_accessory, macos_app_run_loop, macos_install_status_item,
    query_active_display_frame, MacGlobalHotkey, MacLauncherApp, MacNativePanel, MacNativeShell,
    MacPanelGeometry,
};

struct LiveMacRuntime {
    shell: MacNativeShell,
    app: MacLauncherApp,
    router: Arc<QueryRouter>,
    visible: AtomicBool,
}

fn query_router(router: &QueryRouter, q: &str) -> Vec<tomoyo_protocol::ResultItem> {
    router
        .search_fast(q, router.next_generation(), 12, None, None, Default::default())
        .items
}

impl LiveMacRuntime {
    fn toggle(&self) {
        if self.visible.fetch_xor(true, Ordering::AcqRel) {
            self.shell.panel.hide();
            return;
        }
        let items = query_router(&self.router, "");
        let frame = self.app.build_frame_for_query(&items, "", 0, 720, 2);
        let _ = self.shell.render_frame(&frame);
        if let Some(screen) = query_active_display_frame() {
            let geom = MacPanelGeometry::compute_centered_frame(screen, frame.width, frame.height);
            self.shell.panel.show_at(geom);
        }
    }
}

unsafe extern "C" fn on_toggle_signal(ctx: *mut c_void, _id: u32) {
    if ctx.is_null() {
        return;
    }
    let rt = unsafe { &*(ctx as *const LiveMacRuntime) };
    rt.toggle();
}

fn build_macos_engine() -> (Arc<RwLock<TomoyoConfig>>, Arc<QueryRouter>, Arc<PluginHost>) {
    let loaded_cfg = TomoyoConfig::load_or_create();
    let updater = UpdateManager::with_cached(&loaded_cfg.update.repo);
    let config = Arc::new(RwLock::new(loaded_cfg));

    let plugin_host = PluginHost::new(default_plugin_dirs());
    let bridge: Arc<dyn ExternalPluginBridge> = plugin_host.clone();
    let frecency = Arc::new(RwLock::new(FrecencyStore::load_or_default(
        data_dir().join("frecency.json"),
    )));

    let providers: Vec<Arc<dyn Provider>> = vec![
        Arc::new(AppsProvider::with_frecency(config.clone(), frecency.clone())),
        Arc::new(CalcProvider::new()),
        Arc::new(SnippetsProvider::new(config.clone())),
        Arc::new(FlowsProvider::new(config.clone())),
        Arc::new(ScriptCommandsProvider::new(config.clone())),
        Arc::new(KnowledgeHubProvider::new(config.clone())),
        Arc::new(McpProvider::new(config.clone())),
        Arc::new(WebSearchProvider::new(config.clone())),
        Arc::new(EverythingProvider::new(config.clone())),
        Arc::new(ProcessProvider::new(config.clone())),
        Arc::new(SystemProvider::new(Some(bridge.clone()), config.clone(), updater)),
    ];

    let router = Arc::new(
        QueryRouter::new(providers, Some(bridge), frecency).with_config(config.clone()),
    );
    (config, router, plugin_host)
}

fn run_self_test() {
    let (config, router, plugin_host) = build_macos_engine();
    let cfg = config.read().map(|c| c.clone()).unwrap_or_default();
    let app = MacLauncherApp::new(cfg);

    let calc = query_router(&router, "(1024*768)/16");
    assert!(
        calc.iter().any(|r| r.title.contains("49152")),
        "expected calculator hit 49152, got {calc:?}"
    );
    let flows = query_router(&router, "flow");
    assert!(!flows.is_empty(), "expected built-in workflows");

    let frame = app.build_frame_for_query(&flows, "flow", 0, 720, 2);
    assert_eq!(frame.width, 720);
    assert!(!frame.rows.is_empty());

    let plist = app.render_launch_agent_for_bundle("/Applications/Tomoyo.app");
    assert!(plist.contains("dev.tomoyo.launcher"));
    let (_granted, perms) = app.permission_summary(false);
    assert_eq!(perms.len(), 3);

    let discovered = plugin_host.list_plugins().len();
    plugin_host.shutdown_all();
    println!(
        "[OK] tomoyo-macos v{CURRENT_VERSION} self-test passed (calc=49152, flows={}, plugins={discovered}, frame={}x{}).",
        flows.len(),
        frame.width,
        frame.height
    );
}

fn main() {
    init_uptime_clock();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Tomoyo v{CURRENT_VERSION} (macOS)");
        return;
    }
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tomoyo_core::resolve_rust_log_level())
        .try_init();

    if args.iter().any(|a| a == "--self-test") {
        run_self_test();
        return;
    }

    if let Some(q) = args.windows(2).find(|w| w[0] == "--query").map(|w| w[1].as_str()) {
        let (_cfg, router, host) = build_macos_engine();
        for item in query_router(&router, q) {
            println!("{}\t{}", item.title, item.subtitle);
        }
        host.shutdown_all();
        return;
    }

    if !cfg!(target_os = "macos") {
        eprintln!("tomoyo-macos interactive AppKit shell requires macOS (use --self-test or --query on other platforms).");
        let _ = (
            macos_app_init_accessory,
            macos_install_status_item,
            macos_app_run_loop,
            on_toggle_signal as unsafe extern "C" fn(*mut c_void, u32),
        );
        std::process::exit(1);
    }

    let is_silent = args.iter().any(|a| a == "--silent");
    let (config, router, _host) = build_macos_engine();
    let cfg_snap = config.read().map(|c| c.clone()).unwrap_or_default();
    macos_app_init_accessory();

    let panel = match MacNativePanel::create_centered(720, 420) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to initialize macOS NSPanel: {e}");
            std::process::exit(1);
        }
    };
    let rt = Box::leak(Box::new(LiveMacRuntime {
        shell: MacNativeShell { panel, webview: None },
        app: MacLauncherApp::new(cfg_snap.clone()),
        router,
        visible: AtomicBool::new(false),
    }));
    let ctx = (rt as *const LiveMacRuntime).cast_mut().cast::<c_void>();
    let _ = macos_install_status_item(on_toggle_signal, ctx);
    let hk_spec = if cfg_snap.hotkey.trim().is_empty() { "Alt+Space" } else { cfg_snap.hotkey.trim() };
    let _hk = MacGlobalHotkey::register(hk_spec, 1, on_toggle_signal, ctx)
        .or_else(|_| MacGlobalHotkey::register("Alt+Space", 1, on_toggle_signal, ctx));

    if !is_silent {
        rt.toggle();
    }
    macos_app_run_loop();
}

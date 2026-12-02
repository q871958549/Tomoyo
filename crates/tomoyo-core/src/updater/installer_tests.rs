use super::*;

#[test]
fn pick_release_assets_prefers_current_arch_portable_and_setup() {
    let assets = vec![
        CandidateAsset {
            name: "SHA256SUMS-arm64.txt".into(),
            url: "https://example.invalid/SHA256SUMS-arm64.txt".into(),
        },
        CandidateAsset {
            name: "SHA256SUMS.txt".into(),
            url: "https://example.invalid/SHA256SUMS.txt".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-windows-arm64-portable.zip".into(),
            url: "https://example.invalid/arm64.zip".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-windows-x64-portable.zip".into(),
            url: "https://example.invalid/x64.zip".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-windows-x64-setup.exe".into(),
            url: "https://example.invalid/setup.exe".into(),
        },
        CandidateAsset {
            name: "SHA256SUMS-linux.txt".into(),
            url: "https://example.invalid/SHA256SUMS-linux.txt".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-linux-x86_64-core.tar.gz".into(),
            url: "https://example.invalid/linux-core.tar.gz".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-linux-x86_64.tar.gz".into(),
            url: "https://example.invalid/linux.tar.gz".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v2.3.0-linux-arm64.tar.gz".into(),
            url: "https://example.invalid/linux-arm64.tar.gz".into(),
        },
    ];
    let picked = pick_release_assets(&assets);
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        assert_eq!(
            picked.asset_name.as_deref(),
            Some("Tomoyo-v2.3.0-linux-x86_64.tar.gz")
        );
        assert_eq!(
            picked.sha256_url.as_deref(),
            Some("https://example.invalid/SHA256SUMS-linux.txt")
        );
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        assert_eq!(
            picked.asset_name.as_deref(),
            Some("Tomoyo-v2.3.0-linux-arm64.tar.gz")
        );
        assert_eq!(
            picked.sha256_url.as_deref(),
            Some("https://example.invalid/SHA256SUMS-linux.txt")
        );
    }
    #[cfg(all(not(target_os = "linux"), not(target_arch = "aarch64")))]
    {
        assert_eq!(
            picked.portable_name.as_deref(),
            Some("Tomoyo-v2.3.0-windows-x64-portable.zip")
        );
        assert_eq!(
            picked.sha256_url.as_deref(),
            Some("https://example.invalid/SHA256SUMS.txt")
        );
        assert_eq!(
            picked.asset_name.as_deref(),
            Some("Tomoyo-v2.3.0-windows-x64-setup.exe")
        );
    }
    #[cfg(all(not(target_os = "linux"), target_arch = "aarch64"))]
    {
        assert_eq!(
            picked.portable_name.as_deref(),
            Some("Tomoyo-v2.3.0-windows-arm64-portable.zip")
        );
        assert_eq!(
            picked.sha256_url.as_deref(),
            Some("https://example.invalid/SHA256SUMS-arm64.txt")
        );
    }
}

#[test]
fn pick_release_assets_supports_slim_v4_unified_sha256sums() {
    let assets = vec![
        CandidateAsset {
            name: "SHA256SUMS.txt".into(),
            url: "https://example.invalid/SHA256SUMS.txt".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v4.0.1-windows-x64-setup.exe".into(),
            url: "https://example.invalid/win-setup.exe".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v4.0.1-windows-x64-portable.zip".into(),
            url: "https://example.invalid/win-x64.zip".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v4.0.1-windows-arm64-portable.zip".into(),
            url: "https://example.invalid/win-arm64.zip".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v4.0.1-linux-x86_64.tar.gz".into(),
            url: "https://example.invalid/lin-x64.tar.gz".into(),
        },
        CandidateAsset {
            name: "Tomoyo-v4.0.1-linux-arm64.tar.gz".into(),
            url: "https://example.invalid/lin-arm64.tar.gz".into(),
        },
    ];
    let picked = pick_release_assets(&assets);
    assert_eq!(picked.sha256_url.as_deref(), Some("https://example.invalid/SHA256SUMS.txt"));
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    assert_eq!(picked.asset_name.as_deref(), Some("Tomoyo-v4.0.1-linux-arm64.tar.gz"));
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    assert_eq!(picked.asset_name.as_deref(), Some("Tomoyo-v4.0.1-linux-x86_64.tar.gz"));
    #[cfg(all(not(target_os = "linux"), target_arch = "aarch64"))]
    assert_eq!(picked.portable_name.as_deref(), Some("Tomoyo-v4.0.1-windows-arm64-portable.zip"));
    #[cfg(all(not(target_os = "linux"), not(target_arch = "aarch64")))]
    assert_eq!(picked.portable_name.as_deref(), Some("Tomoyo-v4.0.1-windows-x64-portable.zip"));
}

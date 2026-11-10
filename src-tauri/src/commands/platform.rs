//! Platform restrictions belong here rather than in generated-content code.

/// Android's JavaScript interface is accessible to all frames, including opaque
/// sandboxed ones. Do not run untrusted HTML in that bridge-enabled WebView.
/// The Android CSP independently forbids frames if presentation guards regress.
#[tauri::command]
pub(crate) fn artifact_execution_available() -> bool {
    !cfg!(target_os = "android")
}

#[cfg(test)]
mod tests {
    #[test]
    fn android_disables_frames_without_relaxing_other_csp_directives() {
        let desktop: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let android: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.android.conf.json")).unwrap();
        let csp = desktop["app"]["security"]["csp"].as_str().unwrap();
        assert_eq!(
            android["app"]["security"]["csp"].as_str().unwrap(),
            csp.replace("frame-src blob:", "frame-src 'none'")
        );
        assert_eq!(
            super::artifact_execution_available(),
            !cfg!(target_os = "android")
        );
    }
}

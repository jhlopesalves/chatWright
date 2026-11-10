package dev.jhonatan.personalchat

import android.os.Bundle
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    // Edge-to-edge windows do not resize for the IME on recent Android versions.
    // Resize the native WebView itself, including dialogs and fixed-position UI,
    // rather than relying on WebView-version-dependent CSS safe-area values.
    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
      val safe = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      val layout = view.layoutParams as ViewGroup.MarginLayoutParams
      if (layout.leftMargin != safe.left || layout.topMargin != safe.top ||
        layout.rightMargin != safe.right || layout.bottomMargin != safe.bottom) {
        layout.setMargins(safe.left, safe.top, safe.right, safe.bottom)
        view.layoutParams = layout
      }
      // The native viewport already excludes these areas; do not apply them again
      // through the WebView's CSS environment variables.
      WindowInsetsCompat.CONSUMED
    }
  }
}

fn main() {
    // The interface writes its own files under the user's profile (U29): the
    // WebView2 user data is not redirected into the data root.
    tauri_build::build()
}

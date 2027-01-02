# erust

Small widgets and helpers for [egui](https://crates.io/crates/egui) and
[eframe](https://crates.io/crates/eframe) apps, on desktop and in the browser.

```toml
[dependencies]
erust = "0.2"
```

| Item                                                     | What it does                                                     |
| -------------------------------------------------------- | ---------------------------------------------------------------- |
| `toggle`, `toggle_ui_compact`                            | An on/off switch                                                 |
| `dark_mode_widget`                                       | A switch between egui's dark and light looks                     |
| `load_image_from_url`                                    | Fetches an image without blocking, in the browser too            |
| `darken_image`, `create_egui_texture_from_image`         | Dim an image, and hand it to egui                                |
| `AppState`                                               | State with a user, a theme and an avatar, saved between runs     |
| `supabase`                                               | Supabase sign-in, from [`bevy_supa`](https://crates.io/crates/bevy_supa) |

```rust
fn settings(ui: &mut egui::Ui, sound: &mut bool, state: &mut erust::AppState) {
    ui.add(|ui: &mut egui::Ui| erust::toggle_ui_compact(ui, sound));
    if erust::dark_mode_widget(ui, state) {
        println!("dark mode: {}", state.is_dark_mode);
    }
}
```

## Features

| Feature          | What it adds                                                                 |
| ---------------- | ---------------------------------------------------------------------------- |
| `egui` (default) | The widgets, images and `AppState`                                           |
| `tauri`          | Blocking sign-in calls, and a session file to hand a login to another program |

`supabase` is there either way. Use `default-features = false` to have it without
egui.

## License

MIT

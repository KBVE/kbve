use erust::UserState;

#[test]
fn flattened_user_state_rejects_invalid_ids_and_missing_userbase() {
    let mut row = serde_json::to_value(UserState::default()).unwrap();
    row["id"] = serde_json::json!(u64::MAX);
    let restored: UserState = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(restored.user.id, u64::MAX);

    row["id"] = serde_json::json!(-1);
    assert!(serde_json::from_value::<UserState>(row.clone()).is_err());
    row["id"] = serde_json::json!(1);
    row.as_object_mut().unwrap().remove("userbase");
    assert!(serde_json::from_value::<UserState>(row).is_err());
}

#[cfg(feature = "egui")]
mod gui {
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;

    use base64::{Engine, engine::general_purpose::STANDARD};
    use erust::AppState;

    #[derive(Default)]
    struct MemoryStorage(HashMap<String, String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }

        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }

        fn flush(&mut self) {}
    }

    #[test]
    fn saving_repairs_corrupt_storage_without_restoring_pending_image_work() {
        let mut storage = MemoryStorage::default();
        assert!(AppState::load(Some(&storage)).is_none());
        storage.0.insert(eframe::APP_KEY.into(), "{".into());
        assert!(AppState::load(Some(&storage)).is_none());

        let mut state = AppState::new();
        state.increment_counter();
        state.is_loading_image.store(true, Ordering::Release);
        *state.load_error.lock().unwrap() = Some("old error".into());
        state.save(&mut storage);

        let restored = AppState::load(Some(&storage)).unwrap();
        assert_eq!(restored.counter, 2);
        assert!(!restored.is_loading_image.load(Ordering::Acquire));
        assert!(restored.load_error.lock().unwrap().is_none());
    }

    #[test]
    fn a_valid_png_clears_both_kinds_of_decode_failure() {
        let ctx = egui::Context::default();
        let mut state = AppState::new();

        for invalid in ["!".to_owned(), STANDARD.encode(b"not an image")] {
            state.load_image_from_base64(&ctx, &invalid);
            assert!(!state.is_loading_image.load(Ordering::Acquire));
            assert!(state.load_error.lock().unwrap().is_some());
            assert!(state.image_texture.lock().unwrap().is_none());
        }

        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 3)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        state.load_image_from_base64(&ctx, &STANDARD.encode(png.into_inner()));
        assert!(!state.is_loading_image.load(Ordering::Acquire));
        assert!(state.load_error.lock().unwrap().is_none());
        let texture = state.image_texture.lock().unwrap();
        assert_eq!(texture.as_ref().unwrap().size(), [2, 3]);
    }
}

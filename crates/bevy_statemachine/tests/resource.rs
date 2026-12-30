use bevy::prelude::*;
use bevy_statemachine::{StateSnapshotPlugin, clear_snapshot, snapshot_version};

#[derive(Resource, Clone)]
#[cfg_attr(
    any(feature = "serde", feature = "bincode"),
    derive(serde::Serialize, serde::Deserialize)
)]
struct Score(u32);

#[test]
fn snapshot_tracks_resource_changes_in_each_enabled_format() {
    let mut app = App::new();
    app.insert_resource(Score(7))
        .add_plugins(StateSnapshotPlugin::<Score>::new());
    app.update();
    let initial = snapshot_version::<Score>();
    assert_eq!(
        initial,
        u64::from(cfg!(any(feature = "serde", feature = "bincode")))
    );
    app.update();
    assert_eq!(snapshot_version::<Score>(), initial);

    app.world_mut().resource_mut::<Score>().0 = 42;
    app.update();
    assert_eq!(snapshot_version::<Score>(), initial * 2);
    #[cfg(feature = "serde")]
    assert_eq!(bevy_statemachine::get_snapshot::<Score>().unwrap().0, 42);
    #[cfg(feature = "bincode")]
    {
        let bytes = bevy_statemachine::get_snapshot_binary::<Score>().unwrap();
        let (score, used): (Score, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(score.0, 42);
        assert_eq!(used, bytes.len());
    }
    clear_snapshot::<Score>();
    assert_eq!(snapshot_version::<Score>(), 0);
}

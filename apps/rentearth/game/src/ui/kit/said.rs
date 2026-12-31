//! Words of the catalogue on a `Text`, said again in a language changed to.

use std::fmt::Display;

use bevy::prelude::*;
use kbve_i18n::I18n;

/// What a text says: a key of the catalogue and what goes in its `{{n}}`, or
/// words the same in any language.
#[derive(Component, Clone, Debug, PartialEq)]
#[require(Text)]
pub struct Said {
    key: &'static str,
    with: Option<String>,
    plain: bool,
}

impl Said {
    pub const fn key(key: &'static str) -> Self {
        Self {
            key,
            with: None,
            plain: false,
        }
    }

    pub const fn plain(words: &'static str) -> Self {
        Self {
            key: words,
            with: None,
            plain: true,
        }
    }

    pub fn with(key: &'static str, n: impl Display) -> Self {
        Self {
            key,
            with: Some(n.to_string()),
            plain: false,
        }
    }

    /// As it reads on a screen, in capitals.
    pub fn read(&self, words: &I18n) -> String {
        match (self.plain, &self.with) {
            (true, _) => self.key.to_owned(),
            (_, Some(n)) => words.fmt(self.key, &[("n", n)]).to_uppercase(),
            (_, None) => words.get(self.key).to_uppercase(),
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        say.run_if(resource_exists::<I18n>)
            .before(bevy::ui::UiSystems::Prepare),
    );
}

fn say(words: Res<I18n>, mut texts: Query<(Ref<Said>, &mut Text)>) {
    for (said, mut text) in &mut texts {
        if !said.is_changed() && !words.is_changed() {
            continue;
        }
        let now = said.read(&words);
        if text.0 != now {
            text.0 = now;
        }
    }
}

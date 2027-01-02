# holy

Derive macros that keep a struct's rules next to its fields: clean and check
input, and generate getters, setters, observers and test values.

```toml
[dependencies]
holy = "0.2"
```

| Derive     | What you get                                                            |
| ---------- | ----------------------------------------------------------------------- |
| `Sanitize` | `sanitize()`, which cleans every field and then checks it               |
| `Getters`  | `name()` for a field called `name`                                      |
| `Setters`  | `set_name(value)`                                                       |
| `Observer` | A `<Struct>Observers` type that holds callbacks for the fields you mark |
| `Fuzz`     | `fuzz_default()` and `fuzz_with(rng)`, for tests                        |

## Sanitize

`sanitize` rules rewrite a value, in the order written. `validate` rules then
accept or refuse it.

```rust
use holy::Sanitize;

#[derive(Sanitize)]
struct Registration {
    #[holy(sanitize = "trim, lowercase", validate = "email")]
    email: String,
    #[holy(sanitize = "trim, control_strip, truncate(40)", validate = "non_empty")]
    display_name: String,
}

let mut form = Registration {
    email: "  User@Example.COM ".into(),
    display_name: " Ada ".into(),
};
assert!(form.sanitize().is_ok());
assert_eq!(form.email, "user@example.com");

let mut bad = Registration {
    email: "nope".into(),
    display_name: "   ".into(),
};
let errors = bad.sanitize().unwrap_err();
assert_eq!(errors.len(), 2);
assert_eq!(errors[0].field, "email");
```

Every failing field is reported, not only the first. An `Option<String>` that is
`None` is skipped.

| `sanitize` rule   | Effect                                                                                 |
| ----------------- | -------------------------------------------------------------------------------------- |
| `trim`            | Removes the space around the text                                                      |
| `lowercase`       | Lowercases it                                                                          |
| `uppercase`       | Uppercases it                                                                          |
| `alphanumeric`    | Keeps letters and digits only                                                          |
| `escape_html`     | Turns `& < > " '` into HTML entities                                                   |
| `nul_strip`       | Drops `\0` bytes                                                                       |
| `control_strip`   | Drops control, bidirectional override and zero-width characters, newlines included     |
| `slug`            | Lowercase ASCII letters and digits, with single dashes between                         |
| `truncate(N)`     | Cuts to at most `N` bytes, never inside a character                                    |
| `clamp(min, max)` | For numbers: keeps the value in the range                                              |

`control_strip` is for single-line text. It removes line breaks, so do not use it
on a body of Markdown.

`validate` rules: `captcha_token`, `discord_server`, `email`, `github_url`,
`hex_code`, `no_html`, `non_empty`, `service`, `ulid`, `url` and `username`.

An unknown rule, or a rule on the wrong type of field, is a compile error.

## Getters and Setters

```rust
use holy::{Getters, Setters};

#[derive(Getters, Setters)]
pub struct User {
    pub name: String,
    pub age: u32,
}

let mut user = User { name: "Ada".into(), age: 36 };
user.set_age(37);
assert_eq!(user.name(), "Ada");
assert_eq!(*user.age(), 37);
```

A method is as visible as its field. `#[holy(public)]` and `#[holy(private)]`
change that, and `#[holy(skip)]` leaves the field out. Generic structs work.

## Observer

Mark fields with `#[holy(observe)]`. You decide when to notify: changing the
field does not do it for you.

```rust
use holy::Observer;

#[derive(Observer)]
pub struct Sensor {
    #[holy(observe)]
    pub temperature: f64,
    pub name: String,
}

let sensor = Sensor { temperature: 20.5, name: "attic".into() };
let mut observers = SensorObservers::new();
observers.add_temperature_observer(|s| println!("{}: {}", s.name, s.temperature));
observers.notify_temperature_observers(&sensor);
```

## Fuzz

`fuzz_default()` gives fixed values that meet the limits. `fuzz_with(&mut rng)`
gives random ones, and needs [`rand`](https://crates.io/crates/rand) in your crate.

```rust
use holy::Fuzz;

#[derive(Fuzz)]
pub struct Player {
    #[holy(fuzz = "alphanumeric(3, 8)")]
    pub name: String,
    #[holy(fuzz = "range(1, 100)")]
    pub level: u32,
}

let player = Player::fuzz_default();
assert!((3..=8).contains(&player.name.len()));
assert!((1..=100).contains(&player.level));
```

Limits: `ascii(min, max)` and `alphanumeric(min, max)` for the length of a
`String`, `range(min, max)` for a number.

## License

MIT

[![Jedi Crate](https://kbve.com/assets/images/brand/crates/jedicrate.png)](https://kbve.com/application/rust/#jedi)

## Jedi

Jedi is the Juggernaut Electronic Data Interchange (EDI) package.
This library aims to provide a robust and efficient data exchange layer, designed to handle various EDI standards and protocols.
With Jedi, you can streamline the process of exchanging electronic documents between businesses, ensuring seamless integration and communication across different systems.

### Features

- **Comprehensive EDI Support**: Jedi supports a wide range of EDI standards, making it a versatile choice for businesses of all sizes and industries.

- **Scalable Architecture**: Built with scalability in mind, Jedi can handle high volumes of data and transactions, ensuring reliability even under heavy load.

- **Secure Data Exchange**: Security is a top priority in Jedi, offering robust encryption and secure transmission protocols to protect sensitive information.

- **Easy Integration**: With a well-designed API, Jedi can be easily integrated into existing systems, reducing the complexity of setting up and maintaining EDI processes.

- **Extensible**: The library is designed to be extensible, allowing developers to add custom functionalities and adapt it to their specific needs.

This library provides a data exchange layer extended through the holy crate.

### Contributing

We welcome contributions to the Jedi project! If you have an idea for a new feature or have found a bug, please open an issue or submit a pull request.
For detailed contribution guidelines, please refer to the CONTRIBUTING.md file in the repository.

Check out our [discord](https://kbve.com/discord/).

Run local checks with `moon run jedi:format jedi:lint jedi:test`.

### Unreleased API changes

The workspace still records version 0.2.3. These changes require a breaking release and coordinated consumer updates.

- The ClickHouse builders `factorio::build_current_sql`, `build_snapshots_sql`, `build_players_sql`, `build_chat_sql`, `build_rotations_sql`, `logs::build_query_sql` and `logs::build_error_groups_sql` now return `BoundSql`. Use `query.select(config).await` so the server receives both the SQL and its bound parameters. Passing only `query.sql` drops the values.
- Existing dashboard calls to `run_query` and `run_stats` keep their parameter types. For explicit time windows or heartbeat filtering, use `logs::LogsQueryWindow` with `logs::run_query_window` or `logs::LogsStatsWindow` with `logs::run_stats_window`.
- Existing game clients can still await `client_versions(game_id)` and `resolve_download`. Call `ItchClient::versions_from_uploads` to reuse an existing upload snapshot.
- PostgreSQL callers constructing `PgPoolConfig` directly must supply `acquire_timeout`. The built-in configuration uses three seconds.

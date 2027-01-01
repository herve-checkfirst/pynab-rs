//! Scratch databases for the tests of nabz that need PostgreSQL: marked
//! `#[ignore]`, their names contain `postgres`, and nabweb-rs/test-web.sh
//! runs them. The tables of nabz's own services come from the migrations of
//! nabweb-rs, as on the rabbit.

use tokio_postgres::Client;

/// The migrations that create the tables nabz writes (and Django's, among
/// them the Clock's).
const MIGRATIONS: [&str; 33] = [
    include_str!("../nabweb-rs/migrations/0001_django.sql"),
    include_str!("../nabweb-rs/migrations/0002_mqtt.sql"),
    include_str!("../nabweb-rs/migrations/0003_bookmarks.sql"),
    include_str!("../nabweb-rs/migrations/0004_podcasts.sql"),
    include_str!("../nabweb-rs/migrations/0005_presence.sql"),
    include_str!("../nabweb-rs/migrations/0006_warren.sql"),
    include_str!("../nabweb-rs/migrations/0007_settings.sql"),
    include_str!("../nabweb-rs/migrations/0008_people.sql"),
    include_str!("../nabweb-rs/migrations/0009_voices.sql"),
    include_str!("../nabweb-rs/migrations/0010_heartbeat.sql"),
    include_str!("../nabweb-rs/migrations/0011_songs.sql"),
    include_str!("../nabweb-rs/migrations/0012_radios.sql"),
    include_str!("../nabweb-rs/migrations/0013_gestures.sql"),
    include_str!("../nabweb-rs/migrations/0014_climate.sql"),
    include_str!("../nabweb-rs/migrations/0015_librivox.sql"),
    include_str!("../nabweb-rs/migrations/0016_gesture_tuning.sql"),
    include_str!("../nabweb-rs/migrations/0017_climate_steady.sql"),
    include_str!("../nabweb-rs/migrations/0018_nostr_help.sql"),
    include_str!("../nabweb-rs/migrations/0019_automations.sql"),
    include_str!("../nabweb-rs/migrations/0020_radio_directory.sql"),
    include_str!("../nabweb-rs/migrations/0021_tag_offers.sql"),
    include_str!("../nabweb-rs/migrations/0022_kin.sql"),
    include_str!("../nabweb-rs/migrations/0023_chime.sql"),
    include_str!("../nabweb-rs/migrations/0024_automations_sent.sql"),
    include_str!("../nabweb-rs/migrations/0025_remote_journal.sql"),
    include_str!("../nabweb-rs/migrations/0026_messages_removed.sql"),
    include_str!("../nabweb-rs/migrations/0027_rabbit_day.sql"),
    include_str!("../nabweb-rs/migrations/0028_census.sql"),
    include_str!("../nabweb-rs/migrations/0029_no_default_town.sql"),
    include_str!("../nabweb-rs/migrations/0030_rabbit_day_greeted.sql"),
    include_str!("../nabweb-rs/migrations/0031_scheduled_as_ready.sql"),
    include_str!("../nabweb-rs/migrations/0032_rain_within_the_hour.sql"),
    include_str!("../nabweb-rs/migrations/0033_exquisite_corpses.sql"),
];

/// The configuration of the scratch database `name`.
fn config(name: &str) -> anyhow::Result<tokio_postgres::Config> {
    let base = std::env::var("NABWEB_TEST_DATABASE")
        .map_err(|_| anyhow::anyhow!("NABWEB_TEST_DATABASE: run nabweb-rs/test-web.sh"))?;
    let mut config: tokio_postgres::Config = base.parse()?;
    config.dbname(name);
    Ok(config)
}

/// A new database `name` (dropped first if there), with these tables.
pub async fn scratch_database(name: &str) -> anyhow::Result<Client> {
    let base = std::env::var("NABWEB_TEST_DATABASE")
        .map_err(|_| anyhow::anyhow!("NABWEB_TEST_DATABASE: run nabweb-rs/test-web.sh"))?;
    let (admin, connection) = tokio_postgres::connect(&base, tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    // One statement each: not in a transaction block.
    admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {name}"))
        .await?;
    admin
        .batch_execute(&format!("CREATE DATABASE {name}"))
        .await?;
    let client = connect(name).await?;
    // In one transaction, as `nabweb-rs migrate` makes a new base: the
    // Weather row created by 0007 then has no town (0029).
    client.batch_execute("BEGIN").await?;
    for migration in MIGRATIONS {
        client.batch_execute(migration).await?;
    }
    client.batch_execute("COMMIT").await?;
    Ok(client)
}

/// One more connection to the scratch database `name` (a transaction of
/// its own).
pub async fn connect(name: &str) -> anyhow::Result<Client> {
    let (client, connection) = config(name)?.connect(tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    Ok(client)
}

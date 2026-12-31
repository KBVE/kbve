//! Against a RabbitMQ container of the version production runs: `moon run rows:test-broker`.

use super::*;
use crate::agones::{AgonesClient, AllocationPipeline};
use crate::config::{Environment, TenantConfig};
use crate::state::AppState;
use futures_lite::StreamExt;
use std::process::Command;
use std::time::Instant;
use uuid::Uuid;

const CLUSTER: &str =
    include_str!("../../../../apps/kube/rabbitmq/manifests/rabbitmq-cluster.yaml");
const ZONE: i32 = 42;

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs");
    assert!(
        out.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

struct Broker {
    name: String,
    port: u16,
}

impl Broker {
    /// Created but not started. The port is fixed, so a restart comes back on the same address.
    fn new() -> Self {
        let image = CLUSTER
            .lines()
            .find_map(|l| l.trim().strip_prefix("image: "))
            .expect("the cluster manifest names its image");
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .unwrap()
            .port();
        let name = format!("rows-mq-test-{}", Uuid::new_v4().simple());
        let publish = format!("127.0.0.1:{port}:5672");
        docker(&[
            "create",
            "--name",
            &name,
            "-p",
            &publish,
            "-e",
            "RABBITMQ_DEFAULT_USER=rows",
            "-e",
            "RABBITMQ_DEFAULT_PASS=rows",
            image,
        ]);
        Self { name, port }
    }

    fn url(&self) -> String {
        format!("amqp://rows:rows@127.0.0.1:{}", self.port)
    }

    fn run(&self, verb: &str) {
        docker(&[verb, &self.name]);
    }

    async fn client(&self) -> (Connection, Channel) {
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            match open_producer(&self.url()).await {
                Ok(c) => return c,
                Err(e) => assert!(Instant::now() < end, "broker did not come up: {e}"),
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", "-v", &self.name])
            .output();
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(90);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn shut_down() -> ShutDownMessage {
    ShutDownMessage {
        customer_guid: Uuid::nil().to_string(),
        zone_instance_id: ZONE,
    }
}

/// Publishes one shut-down and reads it back; the queue goes with the client's connection.
async fn assert_delivers(broker: &Broker, producer: &MqProducer) {
    let (_conn, ch) = broker.client().await;
    let queue = ch
        .queue_declare(
            "".into(),
            QueueDeclareOptions {
                exclusive: true,
                ..Default::default()
            },
            FieldTable::default(),
        )
        .await
        .unwrap();
    ch.queue_bind(
        queue.name().clone(),
        SHUTDOWN_EXCHANGE.into(),
        "ows.servershutdown.7".into(),
        QueueBindOptions::default(),
        FieldTable::default(),
    )
    .await
    .unwrap();
    let mut consumer = ch
        .basic_consume(
            queue.name().clone(),
            "test".into(),
            BasicConsumeOptions::default(),
            FieldTable::default(),
        )
        .await
        .unwrap();

    producer.publish_shut_down(7, &shut_down()).await.unwrap();

    let got = tokio::time::timeout(Duration::from_secs(5), consumer.next())
        .await
        .expect("a confirmed message is delivered")
        .unwrap()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&got.data),
        r#"{"customer_guid":"00000000-0000-0000-0000-000000000000","zone_instance_id":42}"#
    );
}

async fn consumer_count(ch: &Channel, queue: &str) -> Option<u32> {
    ch.queue_declare(
        queue.into(),
        QueueDeclareOptions {
            passive: true,
            ..Default::default()
        },
        FieldTable::default(),
    )
    .await
    .ok()
    .map(|q| q.consumer_count())
}

/// The alert `RabbitmqRowsConsumersLost` counts one consumer on this queue per pod.
async fn assert_one_consumer(broker: &Broker) {
    let end = Instant::now() + Duration::from_secs(90);
    loop {
        // A passive declare of a missing queue closes the channel.
        let (_conn, ch) = broker.client().await;
        let count = consumer_count(&ch, "rows.shutdown.0").await;
        if count == Some(1) {
            return;
        }
        assert!(Instant::now() < end, "consumers: {count:?}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn service() -> Arc<OWSService> {
    service_with(None, None)
}

fn service_with(mq: Option<MqProducer>, agones: Option<AgonesClient>) -> Arc<OWSService> {
    let db = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://u:p@127.0.0.1:1/none")
        .unwrap();
    let state = AppState::builder()
        .db(db)
        .tenant(TenantConfig {
            customer_guid: Uuid::new_v4(),
            slug: "test".into(),
            environment: Environment::Dev,
        })
        .mq(mq)
        .agones(agones)
        .build()
        .unwrap();
    Arc::new(OWSService::new(state))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_late_broker_is_picked_up() {
    let broker = Broker::new();
    let producer = MqProducer::spawn(&broker.url());
    let err = producer
        .publish_shut_down(7, &shut_down())
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::NotSent(_)), "{err}");
    assert!(!producer.is_connected());

    broker.run("start");
    until("the producer connects", || producer.is_connected()).await;
    assert_delivers(&broker, &producer).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_broker_restart_brings_back_the_producer_and_the_consumer() {
    let broker = Broker::new();
    broker.run("start");
    let producer = MqProducer::spawn(&broker.url());
    spawn_consumer(&broker.url(), 0, service()).await;
    until("the producer connects", || producer.is_connected()).await;
    assert_one_consumer(&broker).await;

    broker.run("stop");
    until("the producer sees it", || !producer.is_connected()).await;
    let err = producer
        .publish_shut_down(7, &shut_down())
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::NotSent(_)), "{err}");

    broker.run("start");
    until("the producer is back", || producer.is_connected()).await;
    assert_delivers(&broker, &producer).await;
    assert_one_consumer(&broker).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn the_consumer_comes_back_without_a_producer() {
    let broker = Broker::new();
    broker.run("start");
    spawn_consumer(&broker.url(), 0, service()).await;
    // rabbitmqctl as root before the server is up leaves it a cookie it cannot read.
    until("the broker starts", || {
        docker(&["logs", &broker.name]).contains("Server startup complete")
    })
    .await;
    // `client` would declare the exchanges, so ask the broker itself.
    until("the consumer starts", || {
        let out = docker(&["exec", &broker.name, "rabbitmqctl", "-q", "list_consumers"]);
        out.contains("rows.shutdown.0")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_closed_channel_is_replaced() {
    let broker = Broker::new();
    broker.run("start");
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    let old = producer.link.borrow().clone().unwrap().channel;
    // The broker closes the channel on a publish to an exchange it does not have.
    let err = producer.send("no.such.exchange", "x", b"{}").await;
    assert!(
        matches!(err, Err(PublishError::Unconfirmed(_))),
        "the broker's refusal reaches the caller: {err:?}"
    );
    until("a new channel", || {
        !old.status().connected() && producer.is_connected()
    })
    .await;
    assert_delivers(&broker, &producer).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn only_a_message_on_a_queue_counts_as_sent() {
    let broker = Broker::new();
    broker.run("start");
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    let err = producer
        .publish_shut_down(999, &shut_down())
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::Unroutable(_)), "{err}");
    assert!(producer.is_connected());

    broker.run("pause");
    let asked = Instant::now();
    let err = producer
        .publish_shut_down(999, &shut_down())
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::Unconfirmed(_)), "{err}");
    assert!(asked.elapsed() < CONFIRM_TIMEOUT * 2);
    until("a silent broker counts as down", || {
        !producer.is_connected()
    })
    .await;

    broker.run("unpause");
    until("the producer is back", || producer.is_connected()).await;
    assert_delivers(&broker, &producer).await;
}

fn shut_down_of(zone_instance_id: i32) -> ShutDownMessage {
    ShutDownMessage {
        zone_instance_id,
        ..shut_down()
    }
}

/// A queue for world server 7 that outlives every connection.
async fn keep_queue(broker: &Broker, exchange: &str) {
    let (conn, ch) = broker.client().await;
    ch.queue_declare(
        "kept".into(),
        QueueDeclareOptions {
            durable: true,
            ..Default::default()
        },
        FieldTable::default(),
    )
    .await
    .unwrap();
    ch.queue_bind(
        "kept".into(),
        exchange.into(),
        format!("{exchange}.7").into(),
        QueueBindOptions::default(),
        FieldTable::default(),
    )
    .await
    .unwrap();
    conn.close(0, "done".into()).await.unwrap();
}

/// The zones of the messages in the kept queue.
async fn kept(broker: &Broker) -> Vec<i32> {
    let (_conn, ch) = broker.client().await;
    let mut zones = Vec::new();
    while let Some(got) = ch
        .basic_get("kept".into(), BasicGetOptions { no_ack: true })
        .await
        .unwrap()
    {
        let msg: ShutDownMessage = serde_json::from_slice(&got.delivery.data).unwrap();
        zones.push(msg.zone_instance_id);
    }
    zones
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn publishes_at_the_same_time_each_get_their_own_answer() {
    let broker = Broker::new();
    broker.run("start");
    keep_queue(&broker, SHUTDOWN_EXCHANGE).await;
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    let mut asks = tokio::task::JoinSet::new();
    for n in 0..2000 {
        let producer = producer.clone();
        let server = if n % 2 == 0 { 7 } else { 999 };
        asks.spawn(async move {
            (
                server,
                producer.publish_shut_down(server, &shut_down()).await,
            )
        });
    }
    let answers = asks.join_all().await;
    let mut tally = std::collections::BTreeMap::new();
    for (server, answer) in answers {
        let answer = answer.map_or_else(|e| e.result_label(), |()| "confirmed");
        *tally.entry((server, answer)).or_insert(0) += 1;
    }
    // A loaded machine may leave some without an answer in time, never with another's.
    assert!(
        tally.contains_key(&(7, "confirmed")) && tally.contains_key(&(999, "unroutable")),
        "{tally:?}"
    );
    assert!(
        !tally.contains_key(&(7, "unroutable")) && !tally.contains_key(&(999, "confirmed")),
        "{tally:?}"
    );
}

/// The first one makes `rows` close the connection while the second still waits.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_message_reported_as_not_sent_never_arrives() {
    let broker = Broker::new();
    broker.run("start");
    keep_queue(&broker, SHUTDOWN_EXCHANGE).await;
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    broker.run("pause");
    let (first, second) = (shut_down_of(1), shut_down_of(2));
    let (first, second) = tokio::join!(producer.publish_shut_down(7, &first), async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        producer.publish_shut_down(7, &second).await
    });
    broker.run("unpause");
    assert!(
        matches!(first, Err(PublishError::Unconfirmed(_))),
        "{first:?}"
    );
    assert!(
        matches!(second, Err(PublishError::NotSent(_))),
        "{second:?}"
    );

    until("the producer is back", || producer.is_connected()).await;
    producer
        .publish_shut_down(7, &shut_down_of(3))
        .await
        .unwrap();
    let kept = kept(&broker).await;
    assert!(kept.contains(&3) && !kept.contains(&2), "{kept:?}");
}

/// Our own close is answered with the same error kind that refuses a publish on a closed channel.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_close_by_rows_leaves_a_waiting_publish_unknown() {
    let broker = Broker::new();
    broker.run("start");
    keep_queue(&broker, SHUTDOWN_EXCHANGE).await;
    let mut unknown = 0;
    for round in 0..5 {
        let (conn, channel) = broker.client().await;
        let (_tx, link) = watch::channel(Some(Link::new(channel)));
        let producer = MqProducer { link };

        broker.run("pause");
        let waiting =
            tokio::spawn(async move { producer.publish_shut_down(7, &shut_down_of(round)).await });
        tokio::time::sleep(Duration::from_millis(200)).await;
        let closing = tokio::spawn(async move { conn.close(0, "test".into()).await });
        tokio::time::sleep(Duration::from_millis(200)).await;
        broker.run("unpause");

        let answer = waiting.await.unwrap();
        let _ = closing.await.unwrap();
        assert!(kept(&broker).await.contains(&round), "it went out");
        match answer {
            Ok(()) => {}
            Err(PublishError::Unconfirmed(_)) => unknown += 1,
            Err(e) => panic!("round {round}: {e}"),
        }
    }
    assert!(unknown > 0, "no close came before its confirm");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_broker_that_dies_leaves_a_waiting_publish_unknown() {
    let broker = Broker::new();
    broker.run("start");
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    broker.run("pause");
    let asked = Instant::now();
    let waiting = tokio::spawn(async move { producer.publish_shut_down(7, &shut_down()).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    broker.run("kill");
    let err = waiting.await.unwrap().unwrap_err();
    assert!(matches!(err, PublishError::Unconfirmed(_)), "{err}");
    assert!(asked.elapsed() < CONFIRM_TIMEOUT, "the lost link ends it");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_cancelled_request_does_not_take_its_publish_along() {
    let broker = Broker::new();
    broker.run("start");
    keep_queue(&broker, SHUTDOWN_EXCHANGE).await;
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;

    broker.run("pause");
    let first = shut_down_of(1);
    let gave_up = tokio::time::timeout(
        Duration::from_millis(200),
        producer.publish_shut_down(7, &first),
    )
    .await;
    assert!(gave_up.is_err(), "{gave_up:?}");
    until("the silent broker is noticed all the same", || {
        !producer.is_connected()
    })
    .await;

    broker.run("unpause");
    until("the producer is back", || producer.is_connected()).await;
    producer
        .publish_shut_down(7, &shut_down_of(2))
        .await
        .unwrap();
    let kept = kept(&broker).await;
    assert!(kept.contains(&2), "{kept:?}");
}

/// An API server that answers everything and keeps `METHOD path` of each request.
async fn fake_agones() -> (AgonesClient, Arc<std::sync::Mutex<Vec<String>>>) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let app = axum::Router::new().fallback(move |req: axum::extract::Request| async move {
        let line = format!("{} {}", req.method(), req.uri().path());
        log.lock().unwrap().push(line);
        axum::Json(serde_json::json!({}))
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let _ = rustls::crypto::ring::default_provider().install_default();
    (AgonesClient::at(&url), seen)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_join_without_an_agones_client_sends_nothing() {
    let broker = Broker::new();
    broker.run("start");
    keep_queue(&broker, SPINUP_EXCHANGE).await;
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;
    let svc = service_with(Some(producer.clone()), None);

    for stalled in [false, true] {
        if stalled {
            broker.run("pause");
        }
        for _ in 0..2 {
            let asked = Instant::now();
            let pipeline = AllocationPipeline::new(Uuid::nil(), "Zone", &svc.state().db, 0);
            let answer = svc
                .allocate_and_track(pipeline, Uuid::nil(), "Hero", "Zone")
                .await;
            assert!(
                matches!(answer, Err(crate::error::RowsError::Unavailable(_))),
                "{answer:?}"
            );
            assert!(asked.elapsed() < Duration::from_secs(1));
        }
    }
    assert!(producer.is_connected(), "nothing waited on the broker");
    broker.run("unpause");
    assert_eq!(kept(&broker).await, Vec::<i32>::new());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs docker: moon run rows:test-broker"]
async fn a_spin_up_from_an_older_pod_starts_no_server() {
    let broker = Broker::new();
    broker.run("start");
    let producer = MqProducer::spawn(&broker.url());
    until("the producer connects", || producer.is_connected()).await;
    let (agones, seen) = fake_agones().await;
    let svc = service_with(Some(producer.clone()), Some(agones));
    spawn_consumer(&broker.url(), 0, svc.clone()).await;
    assert_one_consumer(&broker).await;

    let guid = svc.state().config.customer_guid.to_string();
    let spin_up = SpinUpMessage {
        customer_guid: guid.clone(),
        world_server_id: 0,
        zone_instance_id: 0,
        map_name: "Map".into(),
        port: 0,
        seed: 0,
        biome: None,
    };
    for _ in 0..2 {
        let err = producer.publish_spin_up(0, &spin_up).await.unwrap_err();
        assert!(matches!(err, PublishError::Unroutable(_)), "{err}");
    }

    // A shut-down sent after them is handled, so they would have been too.
    svc.state().zone_servers.insert(ZONE, "gs-1".into());
    let stop = ShutDownMessage {
        customer_guid: guid,
        zone_instance_id: ZONE,
    };
    producer.publish_shut_down(0, &stop).await.unwrap();
    until("the shut-down is handled", || {
        !seen.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(
        *seen.lock().unwrap(),
        ["DELETE /apis/agones.dev/v1/namespaces/test/gameservers/gs-1"]
    );
}

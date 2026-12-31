use lapin::{
    Channel, Confirmation, Connection, ConnectionProperties, Consumer, ErrorKind, ExchangeKind,
    options::*,
    types::{AMQPValue, FieldTable},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Notify, watch};
use tracing::{Instrument, error, info, warn};

use crate::service::OWSService;

#[derive(Debug, Serialize)]
pub struct SpinUpMessage {
    pub customer_guid: String,
    pub world_server_id: i32,
    pub zone_instance_id: i32,
    pub map_name: String,
    pub port: i32,
    /// `0` = handcrafted map (no PCG).
    pub seed: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub biome: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ShutDownMessage {
    pub customer_guid: String,
    pub zone_instance_id: i32,
}

/// What the caller may do next depends on whether the message can still arrive.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    /// The broker does not have the message; sending it again cannot do the work twice.
    #[error("not sent: {0}")]
    NotSent(String),
    /// The broker is up but no queue is bound for this key, so it dropped the message.
    #[error("no queue takes {0}")]
    Unroutable(String),
    /// The broker may have the message; sending it again can do the work twice.
    #[error("not confirmed: {0}")]
    Unconfirmed(String),
}

impl PublishError {
    fn result_label(&self) -> &'static str {
        match self {
            Self::NotSent(_) => "not_sent",
            Self::Unroutable(_) => "unroutable",
            Self::Unconfirmed(_) => "unconfirmed",
        }
    }
}

const SPINUP_EXCHANGE: &str = "ows.serverspinup";
const SHUTDOWN_EXCHANGE: &str = "ows.servershutdown";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A join waits on this, and as long again for a publish before it, so it stays short.
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
const PRODUCER_MAX_BACKOFF: Duration = Duration::from_secs(15);
/// Catches a lost channel that raised no connection event.
const LINK_CHECK_INTERVAL: Duration = Duration::from_secs(5);

const PRODUCER_UP: &str = "rows_mq_producer_up";
const PUBLISH_TOTAL: &str = "rows_mq_publish_total";

#[derive(Clone)]
struct Link {
    channel: Channel,
    /// Tells the supervisor that the broker stopped answering on a channel that looks open.
    suspect: Arc<Notify>,
    /// Held by the one publish in flight, because lapin gives a returned message to whichever
    /// confirm comes next. `true` once an answer stayed out: nothing more may go out here.
    silent: Arc<Mutex<bool>>,
}

impl Link {
    fn new(channel: Channel) -> Self {
        Self {
            channel,
            suspect: Arc::new(Notify::new()),
            silent: Arc::default(),
        }
    }
}

/// Publishes over one connection that a background task keeps open for the life of the process.
#[derive(Clone)]
pub struct MqProducer {
    link: watch::Receiver<Option<Link>>,
}

impl MqProducer {
    /// Returns at once; [`Self::is_connected`] says when the broker is there.
    pub fn spawn(url: &str) -> Self {
        metrics::describe_gauge!(
            PRODUCER_UP,
            "1 while rows can publish spin-up and shut-down messages to RabbitMQ"
        );
        metrics::describe_counter!(
            PUBLISH_TOTAL,
            "Spin-up and shut-down publishes by result: confirmed, unroutable, not_sent, unconfirmed"
        );
        metrics::gauge!(PRODUCER_UP).set(0.0);
        let (tx, rx) = watch::channel(None);
        tokio::spawn(keep_producer_open(url.to_owned(), tx));
        Self { link: rx }
    }

    pub fn is_connected(&self) -> bool {
        self.link
            .borrow()
            .as_ref()
            .is_some_and(|l| l.channel.status().connected())
    }

    pub async fn publish_spin_up(
        &self,
        world_server_id: i32,
        msg: &SpinUpMessage,
    ) -> Result<(), PublishError> {
        self.publish(SPINUP_EXCHANGE, world_server_id, msg).await
    }

    pub async fn publish_shut_down(
        &self,
        world_server_id: i32,
        msg: &ShutDownMessage,
    ) -> Result<(), PublishError> {
        self.publish(SHUTDOWN_EXCHANGE, world_server_id, msg).await
    }

    /// `Ok` only once the broker has confirmed the message and put it on a queue.
    ///
    /// Runs in its own task: a caller that goes away must not leave a confirm unread.
    async fn publish<M: Serialize>(
        &self,
        exchange: &'static str,
        world_server_id: i32,
        msg: &M,
    ) -> Result<(), PublishError> {
        let payload = serde_json::to_vec(msg).map_err(|e| PublishError::NotSent(e.to_string()))?;
        let routing_key = format!("{exchange}.{world_server_id}");
        let producer = self.clone();
        let sending = async move {
            let result = producer.send(exchange, &routing_key, &payload).await;
            let label = match &result {
                Ok(()) => "confirmed",
                Err(e) => e.result_label(),
            };
            metrics::counter!(PUBLISH_TOTAL, "exchange" => exchange, "result" => label)
                .increment(1);
            if result.is_ok() {
                info!(routing_key, "Published to RabbitMQ");
            }
            result
        };
        tokio::spawn(sending.in_current_span())
            .await
            .unwrap_or_else(|e| Err(PublishError::Unconfirmed(e.to_string())))
    }

    /// `NotSent` only for what fails before the message is written: from then on nothing but the
    /// broker's own answer tells whether it arrived.
    async fn send(
        &self,
        exchange: &str,
        routing_key: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let link = self
            .link
            .borrow()
            .clone()
            .ok_or_else(|| PublishError::NotSent("RabbitMQ is not connected".into()))?;
        let mut silent = tokio::time::timeout(CONFIRM_TIMEOUT, link.silent.lock())
            .await
            .map_err(|_| PublishError::NotSent("RabbitMQ is too slow".into()))?;
        if *silent {
            return Err(PublishError::NotSent("RabbitMQ stopped answering".into()));
        }

        let answer = async {
            let confirm = link
                .channel
                .basic_publish(
                    exchange.into(),
                    routing_key.into(),
                    BasicPublishOptions {
                        mandatory: true,
                        ..Default::default()
                    },
                    payload,
                    lapin::BasicProperties::default(),
                )
                .await
                .map_err(|e| match e.kind() {
                    ErrorKind::InvalidChannelState(..) | ErrorKind::InvalidConnectionState(_) => {
                        PublishError::NotSent(e.to_string())
                    }
                    _ => PublishError::Unconfirmed(e.to_string()),
                })?;
            confirm
                .await
                .map_err(|e| PublishError::Unconfirmed(e.to_string()))
        };
        match tokio::time::timeout(CONFIRM_TIMEOUT, answer).await {
            Ok(Ok(Confirmation::Ack(None))) => Ok(()),
            Ok(Ok(Confirmation::Ack(Some(_)))) => {
                Err(PublishError::Unroutable(routing_key.to_owned()))
            }
            // Sent when a queue process fails, which can be after it delivered the message.
            Ok(Ok(Confirmation::Nack(_))) => Err(PublishError::Unconfirmed(
                "RabbitMQ failed to handle the message".into(),
            )),
            Ok(Ok(Confirmation::NotRequested)) => Err(PublishError::Unconfirmed(
                "the channel is not in confirm mode".into(),
            )),
            Ok(Err(e)) => Err(e),
            Err(_) => {
                *silent = true;
                link.suspect.notify_one();
                Err(PublishError::Unconfirmed(format!(
                    "no answer from RabbitMQ in {CONFIRM_TIMEOUT:?}"
                )))
            }
        }
    }
}

async fn keep_producer_open(url: String, tx: watch::Sender<Option<Link>>) {
    let mut backoff = Duration::from_secs(1);
    loop {
        match open_producer(&url).await {
            Ok((conn, channel)) => {
                backoff = Duration::from_secs(1);
                let link = Link::new(channel);
                tx.send_replace(Some(link.clone()));
                metrics::gauge!(PRODUCER_UP).set(1.0);
                info!("RabbitMQ producer connected and exchanges declared");

                link_lost(&conn, &link).await;

                tx.send_replace(None);
                metrics::gauge!(PRODUCER_UP).set(0.0);
                warn!("RabbitMQ producer lost its channel; reconnecting");
                let _ = tokio::time::timeout(CONNECT_TIMEOUT, conn.close(0, "reconnecting".into()))
                    .await;
            }
            Err(e) => {
                warn!(error = %e, retry_in = ?backoff, "RabbitMQ unavailable to the producer (non-fatal)");
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(PRODUCER_MAX_BACKOFF);
    }
}

async fn open_producer(url: &str) -> anyhow::Result<(Connection, Channel)> {
    let open = async {
        let conn = Connection::connect(url, ConnectionProperties::default()).await?;
        let channel = conn.create_channel().await?;
        channel
            .confirm_select(ConfirmSelectOptions::default())
            .await?;
        declare_exchanges(&channel).await?;
        Ok::<_, lapin::Error>((conn, channel))
    };
    Ok(tokio::time::timeout(CONNECT_TIMEOUT, open)
        .await
        .map_err(|_| anyhow::anyhow!("no answer in {CONNECT_TIMEOUT:?}"))??)
}

async fn link_lost(conn: &Connection, link: &Link) {
    use futures_lite::StreamExt;

    let mut events = std::pin::pin!(conn.events_listener());
    let mut tick = tokio::time::interval(LINK_CHECK_INTERVAL);
    while conn.status().connected() && link.channel.status().connected() {
        tokio::select! {
            _ = link.suspect.notified() => return,
            event = events.next() => {
                if event.is_none() {
                    return;
                }
            }
            _ = tick.tick() => {}
        }
    }
}

/// The exchanges are not durable: a broker restart drops them, so whichever of the producer and
/// the consumer is back first declares them.
async fn declare_exchanges(channel: &Channel) -> Result<(), lapin::Error> {
    for exchange in [SPINUP_EXCHANGE, SHUTDOWN_EXCHANGE] {
        channel
            .exchange_declare(
                exchange.into(),
                ExchangeKind::Direct,
                ExchangeDeclareOptions::default(),
                FieldTable::default(),
            )
            .await?;
    }
    Ok(())
}

/// Non-fatal: runs in the background and reconnects with backoff for the life of the process.
pub async fn spawn_consumer(url: &str, world_server_id: i32, svc: Arc<OWSService>) {
    let url = url.to_owned();
    tokio::spawn(async move {
        const MAX_BACKOFF: Duration = Duration::from_secs(60);
        let mut backoff = Duration::from_secs(1);
        loop {
            let conn = match Connection::connect(&url, ConnectionProperties::default()).await {
                Ok(c) => c,
                Err(e) => {
                    warn!(error = %e, retry_in = ?backoff, "RabbitMQ consumer unavailable (non-fatal)");
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };
            match consume(&conn, world_server_id, svc.clone()).await {
                Ok(()) => {
                    warn!("RabbitMQ consumer stopped; reconnecting");
                    backoff = Duration::from_secs(1);
                }
                Err(e) => warn!(error = %e, retry_in = ?backoff, "RabbitMQ consumer setup failed"),
            }
            let _ = conn.close(0, "reconnecting".into()).await;
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    });
}

/// Returns once the consumer has ended, which only happens when the channel or connection does.
async fn consume(
    conn: &Connection,
    world_server_id: i32,
    svc: Arc<OWSService>,
) -> anyhow::Result<()> {
    let channel = conn.create_channel().await?;
    declare_exchanges(&channel).await?;

    // One pod consumes a world server's queue at a time. Single-active-consumer rather than
    // exclusive, so a rolling update's new pod waits as a standby instead of being refused
    // RESOURCE_LOCKED. Durable because RabbitMQ 4 refuses transient non-exclusive queues
    // (transient_nonexcl_queues); auto_delete still drops it once no pod consumes.
    let queue = format!("rows.shutdown.{world_server_id}");
    let mut queue_args = FieldTable::default();
    queue_args.insert("x-single-active-consumer".into(), AMQPValue::Boolean(true));
    channel
        .queue_declare(
            queue.as_str().into(),
            QueueDeclareOptions {
                durable: true,
                auto_delete: true,
                ..Default::default()
            },
            queue_args,
        )
        .await
        .map_err(|e| anyhow::anyhow!("declare {queue}: {e}"))?;
    channel
        .queue_bind(
            queue.as_str().into(),
            SHUTDOWN_EXCHANGE.into(),
            format!("{SHUTDOWN_EXCHANGE}.{world_server_id}").into(),
            QueueBindOptions::default(),
            FieldTable::default(),
        )
        .await
        .map_err(|e| anyhow::anyhow!("bind {queue}: {e}"))?;

    let consumer = channel
        .basic_consume(
            queue.as_str().into(),
            "rows-shutdown-consumer".into(),
            BasicConsumeOptions::default(),
            FieldTable::default(),
        )
        .await?;
    info!(world_server_id, "RabbitMQ shutdown consumer started");

    consume_shut_down(consumer, svc).await;
    Ok(())
}

fn tenant_matches(msg_guid: &str, tenant: uuid::Uuid) -> bool {
    uuid::Uuid::parse_str(msg_guid)
        .map(|g| g == tenant)
        .unwrap_or(false)
}

async fn consume_shut_down(mut consumer: Consumer, svc: Arc<OWSService>) {
    use futures_lite::StreamExt;

    while let Some(delivery) = consumer.next().await {
        let delivery = match delivery {
            Ok(d) => d,
            Err(e) => {
                error!(error = %e, "Shutdown consumer delivery error");
                break;
            }
        };

        let msg: ShutDownMessage = match serde_json::from_slice(&delivery.data) {
            Ok(m) => m,
            Err(e) => {
                warn!(error = %e, "Invalid shutdown message payload");
                let _ = delivery.ack(BasicAckOptions::default()).await;
                continue;
            }
        };

        let guid = svc.state().config.customer_guid;
        if !tenant_matches(&msg.customer_guid, guid) {
            warn!(
                msg_guid = %msg.customer_guid,
                tenant_guid = %guid,
                "Dropping shutdown message for a different tenant"
            );
            let _ = delivery.ack(BasicAckOptions::default()).await;
            continue;
        }

        info!(zone = msg.zone_instance_id, "Processing shutdown message");

        if let Some((_, gs_name)) = svc.state().zone_servers.remove(&msg.zone_instance_id) {
            if let Some(ref agones) = svc.state().agones {
                if let Err(e) = agones.deallocate(&gs_name).await {
                    error!(error = %e, gs = %gs_name, "Agones deallocation failed");
                }
            }
        }

        let _ = delivery.ack(BasicAckOptions::default()).await;
    }
}

#[cfg(test)]
mod broker_tests;

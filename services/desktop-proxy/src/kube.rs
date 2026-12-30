use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio_tungstenite::Connector;

pub struct Kube {
    pub base: String,
    /// Re-read per request: a projected service-account token rotates.
    pub token: PathBuf,
    pub client: reqwest::Client,
    pub tls: Connector,
}

pub fn ws_scheme(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_string()
    }
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// The public roots plus the cluster CA, for the apiserver's websocket.
pub fn cluster_tls(ca_pem: Option<&[u8]>) -> anyhow::Result<Connector> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(pem) = ca_pem {
        for cert in CertificateDer::pem_slice_iter(pem) {
            roots.add(cert?)?;
        }
    }
    let config = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(config)))
}

/// Kasm serves its websockify on a self-signed certificate it makes at start.
pub fn any_cert_tls() -> anyhow::Result<Connector> {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, Error, SignatureScheme};

    #[derive(Debug)]
    struct AnyCert(Vec<SignatureScheme>);

    impl ServerCertVerifier for AnyCert {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.clone()
        }
    }

    let provider = provider();
    let schemes = provider
        .signature_verification_algorithms
        .supported_schemes();
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCert(schemes)))
        .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(config)))
}

impl Kube {
    pub async fn bearer(&self) -> Result<String, String> {
        tokio::fs::read_to_string(&self.token)
            .await
            .map(|t| t.trim().to_string())
            .map_err(|e| format!("service account token unreadable: {e}"))
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub async fn get(&self, path: &str) -> Result<reqwest::Response, String> {
        let token = self.bearer().await?;
        self.client
            .get(self.url(path))
            .bearer_auth(token)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("K8s API request failed: {e}"))
    }

    pub async fn put(&self, path: &str, body: &Value) -> Result<reqwest::Response, String> {
        let token = self.bearer().await?;
        self.client
            .put(self.url(path))
            .bearer_auth(token)
            .json(body)
            .send()
            .await
            .map_err(|e| format!("K8s API request failed: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websocket_urls_follow_the_http_scheme() {
        assert_eq!(
            ws_scheme("https://kubernetes.default.svc/x"),
            "wss://kubernetes.default.svc/x"
        );
        assert_eq!(ws_scheme("http://127.0.0.1:1/x"), "ws://127.0.0.1:1/x");
        assert_eq!(ws_scheme("wss://a"), "wss://a");
    }

    #[test]
    fn both_connectors_build() {
        assert!(cluster_tls(None).is_ok());
        assert!(any_cert_tls().is_ok());
        assert!(cluster_tls(Some(b"not a pem")).is_ok());
    }
}

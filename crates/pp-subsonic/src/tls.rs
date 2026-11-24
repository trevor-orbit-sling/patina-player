use rustls::{
    ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Even a pinned self-signed leaf must prove possession of its private key during the handshake.
#[derive(Debug)]
struct Verify {
    system: Arc<rustls::client::WebPkiServerVerifier>,
    pin: Option<String>,
}
impl ServerCertVerifier for Verify {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        host: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let fingerprint = format!("{:x}", Sha256::digest(leaf.as_ref()));
        if let Some(pin) = &self.pin {
            if *pin == fingerprint {
                return Ok(ServerCertVerified::assertion());
            }
        } else if self
            .system
            .verify_server_cert(leaf, chain, host, ocsp, now)
            .is_ok()
        {
            return Ok(ServerCertVerified::assertion());
        }
        Err(Error::General(format!("patina-certificate-{fingerprint}")))
    }
    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.system.verify_tls12_signature(msg, cert, sig)
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.system.verify_tls13_signature(msg, cert, sig)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.system.supported_verify_schemes()
    }
}

pub(crate) fn config(pin: Option<String>) -> crate::Result<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    let system = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .map_err(|_| crate::Error::Tls)?;
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| crate::Error::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Verify { system, pin }))
        .with_no_client_auth())
}

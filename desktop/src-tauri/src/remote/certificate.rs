//! Whether a server is the one it says it is. The system knows whom to trust. Many servers at home and in offices made
//! their certificate themselves: then the user is shown its fingerprint, and only that one certificate is good from then on.

use std::sync::{Arc, Mutex, PoisonError};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use rustls_platform_verifier::Verifier;

/// A certificate that nobody vouches for.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub fingerprint: String,
    pub reason: String,
}

#[derive(Debug)]
pub struct Check {
    system: Verifier,
    /// The fingerprint that the user said yes to.
    trusted: Option<String>,
    refused: Mutex<Option<Refused>>,
}

/// The SHA-256 of a certificate, as other programs show it: `AB:CD:…`.
pub fn fingerprint(certificate: &[u8]) -> String {
    let hash = ring::cipher_suite::TLS13_AES_128_GCM_SHA256.tls13().map(|suite| suite.common.hash_provider.hash(certificate));
    let bytes: Vec<String> = hash.iter().flat_map(|hash| hash.as_ref()).map(|byte| format!("{byte:02X}")).collect();
    bytes.join(":")
}

fn in_words(error: &Error) -> String {
    match error {
        Error::InvalidCertificate(CertificateError::Expired | CertificateError::ExpiredContext { .. }) => "It has expired.".into(),
        Error::InvalidCertificate(CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }) => "It was made for a server with another name.".into(),
        Error::InvalidCertificate(CertificateError::UnknownIssuer) => "The server made it itself, or nobody known vouches for it.".into(),
        Error::InvalidCertificate(CertificateError::Revoked) => "It was called back by the one who gave it out.".into(),
        _ => "This computer does not trust it.".into(),
    }
}

impl Check {
    /// What the last connection was refused for.
    pub fn take_refused(&self) -> Option<Refused> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl ServerCertVerifier for Check {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let own = fingerprint(certificate);
        if !own.is_empty() && self.trusted.as_ref() == Some(&own) {
            return Ok(ServerCertVerified::assertion());
        }
        self.system.verify_server_cert(certificate, others, name, ocsp, now).inspect_err(|error| {
            let before = if self.trusted.is_some() { " It is also not the one that you said yes to before." } else { "" };
            let refused = Refused { fingerprint: own, reason: format!("{}{before}", in_words(error)) };
            *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(refused);
        })
    }

    fn verify_tls12_signature(&self, message: &[u8], certificate: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.system.verify_tls12_signature(message, certificate, signed)
    }

    fn verify_tls13_signature(&self, message: &[u8], certificate: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.system.verify_tls13_signature(message, certificate, signed)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.system.supported_verify_schemes()
    }
}

/// How to encrypt. Many servers want the connection for a file to go on with the encryption of the first one. In TLS 1.3
/// that works only a few times until the server sends something new, so it is only taken from servers that know nothing older.
pub fn config(trusted: Option<String>, is_newest: bool) -> Result<(Arc<ClientConfig>, Arc<Check>), Error> {
    // What is newer needs a compiler for C on every computer that builds this.
    #[allow(deprecated)]
    let provider = Arc::new(ring::default_provider());
    let check = Arc::new(Check { system: Verifier::new(provider.clone())?, trusted, refused: Mutex::new(None) });
    let versions: &[&rustls::SupportedProtocolVersion] = if is_newest { &[&rustls::version::TLS13] } else { &[&rustls::version::TLS12] };
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)?
        .dangerous()
        .with_custom_certificate_verifier(check.clone())
        .with_no_client_auth();
    Ok((Arc::new(config), check))
}

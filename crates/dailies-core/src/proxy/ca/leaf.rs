//! Session host certificates: issued when a session's route is made, served by the proxy
//! for the host the TLS handshake names (SNI), and written to `$DAILIES_HOME/certs` for
//! dev servers that serve TLS themselves (`{{tls.cert}}`, `{{tls.key}}`).

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use dailies_domain::session_url::SessionHost;
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;

use super::{Authority, CaError, create_private_dir, write_private, write_whole};
use crate::proxy::routes::host_of;

/// Where a session host's certificate and private key are on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TlsFiles {
    pub(crate) certificate: PathBuf,
    pub(crate) key: PathBuf,
}

/// The session hosts' certificates. Cloning shares them: workflows issue and remove them
/// while the proxy serves them.
#[derive(Debug, Clone)]
pub(crate) struct Certificates(Arc<Inner>);

struct Inner {
    authority: Authority,
    /// `$DAILIES_HOME/certs`.
    dir: PathBuf,
    /// ring, the one crypto library Dailies builds.
    provider: Arc<CryptoProvider>,
    by_host: RwLock<HashMap<String, Arc<CertifiedKey>>>,
}

impl fmt::Debug for Inner {
    /// The hosts only: no certificate or key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let by_host = self.by_host.read().unwrap_or_else(PoisonError::into_inner);
        f.debug_struct("Certificates")
            .field("authority", &self.authority)
            .field("dir", &self.dir)
            .field("hosts", &by_host.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Certificates {
    /// The certificates `authority` signs, written to `dir`.
    pub(crate) fn new(authority: Authority, dir: PathBuf) -> Self {
        Self(Arc::new(Inner {
            authority,
            dir,
            provider: Arc::new(rustls::crypto::ring::default_provider()),
            by_host: RwLock::default(),
        }))
    }

    /// The CA that signs the certificates.
    pub(crate) fn authority(&self) -> &Authority {
        &self.0.authority
    }

    /// A TLS server config that serves these certificates as they are issued and removed:
    /// TLS 1.2 and 1.3, offering HTTP/1.1 only, since the proxy serves HTTP/1.1 and a
    /// browser must not pick HTTP/2.
    pub(crate) fn server_config(&self) -> Result<Arc<ServerConfig>, CaError> {
        let mut config = ServerConfig::builder_with_provider(Arc::clone(&self.0.provider))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(self.clone()));
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }

    /// Where `host`'s certificate and key go.
    pub(crate) fn files(&self, host: &str) -> TlsFiles {
        TlsFiles {
            certificate: self.0.dir.join(format!("{host}.crt")),
            key: self.0.dir.join(format!("{host}.key")),
        }
    }

    /// Issues a new certificate for `host`, writes it and its key to disk, and serves it
    /// from now on.
    pub(crate) async fn issue(&self, host: &SessionHost) -> Result<TlsFiles, CaError> {
        let (certificates, host) = (self.clone(), host.clone());
        tokio::task::spawn_blocking(move || certificates.issue_now(&host))
            .await
            .map_err(|_| CaError::Panicked)?
    }

    fn issue_now(&self, host: &SessionHost) -> Result<TlsFiles, CaError> {
        let leaf = self.0.authority.issue(host.as_str())?;
        let certified = CertifiedKey::from_der(
            vec![leaf.certificate.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf.key.serialize_der())),
            &self.0.provider,
        )?;
        create_private_dir(&self.0.dir)?;
        let files = self.files(host.as_str());
        write_private(&files.key, &leaf.key.serialize_pem())?;
        write_whole(&files.certificate, &leaf.certificate.pem())?;
        self.0
            .by_host
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(host.as_str().to_owned(), Arc::new(certified));
        Ok(files)
    }

    /// Stops serving `host`'s certificate and deletes its files, if there are any.
    pub(crate) async fn remove(&self, host: &str) -> Result<(), CaError> {
        let (certificates, host) = (self.clone(), host.to_owned());
        tokio::task::spawn_blocking(move || certificates.remove_now(&host))
            .await
            .map_err(|_| CaError::Panicked)?
    }

    fn remove_now(&self, host: &str) -> Result<(), CaError> {
        self.0
            .by_host
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(host);
        let files = self.files(host);
        for path in [files.certificate, files.key] {
            match fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(CaError::io(&path)(error));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl ResolvesServerCert for Certificates {
    /// The certificate of the session host the client names. Without one, the handshake
    /// fails.
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let host = host_of(client_hello.server_name()?);
        self.0
            .by_host
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&host)
            .cloned()
    }
}

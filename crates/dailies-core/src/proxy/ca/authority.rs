//! The certificate authority itself: `ca.crt` and `ca.key` in `$DAILIES_HOME/ca`, made the
//! first time a host starts and kept after that, so the OS has to trust it only once.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use ring::digest::{SHA256, digest};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use time::{Duration, OffsetDateTime};
use tracing::info;

use super::{CaError, create_private_dir, write_private, write_whole};

/// The CA's name. Each certificate it signs names it as the issuer, rebuilt from here
/// rather than read back from `ca.crt`, so changing it would orphan every existing CA.
pub(crate) const COMMON_NAME: &str = "Dailies Development CA";
const ORGANIZATION: &str = "Dailies";

/// How long a new CA stays valid.
const VALID_FOR: Duration = Duration::days(10 * 365);

/// How long a session host's certificate stays valid: under the 825 days macOS accepts
/// for any TLS server certificate.
const LEAF_VALID_FOR: Duration = Duration::days(800);

/// The certificate authority, ready to sign.
pub(crate) struct Authority {
    certificate_file: PathBuf,
    /// The SHA-256 of the certificate, in uppercase hex.
    fingerprint: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Authority {
    /// The CA in `dir`, or a new one written there. `ca.crt` is written last, so it alone
    /// says whether a CA exists: a key without it is left from a creation that didn't
    /// finish, and is replaced.
    pub(crate) fn load_or_create(dir: &Path) -> Result<Self, CaError> {
        create_private_dir(dir)?;
        let certificate_file = dir.join("ca.crt");
        let key_file = dir.join("ca.key");
        if certificate_file.exists() {
            Self::load(certificate_file, &key_file)
        } else {
            Self::create(certificate_file, &key_file)
        }
    }

    fn load(certificate_file: PathBuf, key_file: &Path) -> Result<Self, CaError> {
        let certificate = CertificateDer::from_pem_file(&certificate_file).map_err(|source| {
            CaError::InvalidCertificate {
                path: certificate_file.clone(),
                source,
            }
        })?;
        let key_pem = match fs::read_to_string(key_file) {
            Ok(pem) => pem,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(CaError::MissingKey {
                    key: key_file.to_owned(),
                });
            }
            Err(error) => return Err(CaError::io(key_file)(error)),
        };
        let key = KeyPair::from_pem(&key_pem).map_err(|source| CaError::InvalidKey {
            path: key_file.to_owned(),
            source,
        })?;
        Ok(Self {
            fingerprint: fingerprint(&certificate),
            certificate_file,
            issuer: Issuer::new(params(), key),
        })
    }

    fn create(certificate_file: PathBuf, key_file: &Path) -> Result<Self, CaError> {
        let key = KeyPair::generate()?;
        let mut params = params();
        let now = OffsetDateTime::now_utc();
        // A day early, so a clock that runs a little behind still accepts it.
        params.not_before = now - Duration::days(1);
        params.not_after = now + VALID_FOR;
        let certificate = params.self_signed(&key)?;
        write_private(key_file, &key.serialize_pem())?;
        write_whole(&certificate_file, &certificate.pem())?;
        info!(certificate = %certificate_file.display(), "created the Dailies certificate authority");
        Ok(Self {
            fingerprint: fingerprint(certificate.der()),
            certificate_file,
            issuer: Issuer::new(params, key),
        })
    }

    /// `ca.crt`, the certificate the OS has to trust.
    pub(crate) fn certificate_file(&self) -> &Path {
        &self.certificate_file
    }

    /// The SHA-256 of the certificate in uppercase hex, how the macOS keychain names it.
    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Whether `certificate` (DER) is this CA's certificate.
    pub(crate) fn matches(&self, certificate: &[u8]) -> bool {
        fingerprint(certificate) == self.fingerprint
    }

    /// A new certificate and key for `host`, signed by this CA.
    pub(crate) fn issue(&self, host: &str) -> Result<Leaf, CaError> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::new(vec![host.to_owned()])?;
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, host);
        params.distinguished_name = name;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        // macOS refuses a server certificate without it.
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + LEAF_VALID_FOR;
        let certificate = params.signed_by(&key, &self.issuer)?;
        Ok(Leaf { certificate, key })
    }
}

/// A certificate and its private key, as [`Authority::issue`] made them.
pub(crate) struct Leaf {
    pub(crate) certificate: rcgen::Certificate,
    pub(crate) key: KeyPair,
}

impl fmt::Debug for Authority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authority")
            .field("certificate_file", &self.certificate_file)
            .finish_non_exhaustive()
    }
}

fn fingerprint(certificate: &[u8]) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    digest(&SHA256, certificate)
        .as_ref()
        .iter()
        .flat_map(|byte| {
            [
                HEX_DIGITS[usize::from(byte >> 4)],
                HEX_DIGITS[usize::from(byte & 0xf)],
            ]
        })
        .map(char::from)
        .collect()
}

/// What every Dailies CA is: a root that signs leaf certificates directly, with no
/// intermediates.
fn params() -> CertificateParams {
    let mut name = DistinguishedName::new();
    name.push(DnType::OrganizationName, ORGANIZATION);
    name.push(DnType::CommonName, COMMON_NAME);
    let mut params = CertificateParams::default();
    params.distinguished_name = name;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params
}

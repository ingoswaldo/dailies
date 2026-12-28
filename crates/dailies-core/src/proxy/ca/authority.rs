//! The certificate authority itself: `ca.crt` and `ca.key` in `$DAILIES_HOME/ca`, made the
//! first time a host starts and kept after that, so the OS has to trust it only once.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints,
};
use ring::digest::{SHA256, digest};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use time::{Duration, OffsetDateTime};
use tracing::{info, warn};

use super::{CaError, create_private_dir, restrict_to_owner, write_private, write_whole};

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
    /// It can sign only for names under `localhost`. One made before 1.1.1 can sign for any
    /// site, and stays as it is until the user replaces it: they trusted that certificate.
    is_constrained: bool,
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
        restrict_to_owner(key_file)?;
        let key = KeyPair::from_pem(&key_pem).map_err(|source| CaError::InvalidKey {
            path: key_file.to_owned(),
            source,
        })?;
        let is_constrained = has_name_constraints(&certificate);
        if !is_constrained {
            warn!(certificate = %certificate_file.display(), "this certificate authority can sign for any site; replace it as `dailies trust` says");
        }
        Ok(Self {
            fingerprint: fingerprint(&certificate),
            is_constrained,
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
            is_constrained: true,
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

    /// Whether it can sign only for names under `localhost`.
    pub(crate) fn is_constrained(&self) -> bool {
        self.is_constrained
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

/// Whether `certificate` (DER), one Dailies made, has the name constraints extension. Looks
/// for its object identifier, 2.5.29.30, as nothing here parses certificates.
fn has_name_constraints(certificate: &[u8]) -> bool {
    const NAME_CONSTRAINTS: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x1e];
    certificate
        .windows(NAME_CONSTRAINTS.len())
        .any(|bytes| bytes == NAME_CONSTRAINTS)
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
/// intermediates, and only for names under `localhost`. Whoever gets hold of its key can't
/// use it to pose as any other site.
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
    params.name_constraints = Some(NameConstraints {
        // `localhost` and every name under it.
        permitted_subtrees: vec![GeneralSubtree::DnsName("localhost".to_owned())],
        // Permitted DNS names say nothing about IP addresses, so all of them are excluded.
        excluded_subtrees: vec![
            GeneralSubtree::IpAddress(CidrSubnet::V4([0; 4], [0; 4])),
            GeneralSubtree::IpAddress(CidrSubnet::V6([0; 16], [0; 16])),
        ],
    });
    params
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use rustls::RootCertStore;
    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::pki_types::{ServerName, UnixTime};

    use super::*;

    /// Whether a client that trusts only `authority` accepts the certificate it issues for
    /// `host`.
    fn is_accepted(authority: &Authority, host: &str) -> bool {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_file(authority.certificate_file()).unwrap())
            .unwrap();
        let verifier = WebPkiServerVerifier::builder_with_provider(
            Arc::new(roots),
            Arc::new(rustls::crypto::ring::default_provider()),
        )
        .build()
        .unwrap();
        let leaf = authority.issue(host).unwrap();
        let name = ServerName::try_from(host.to_owned()).unwrap();
        verifier
            .verify_server_cert(leaf.certificate.der(), &[], &name, &[], UnixTime::now())
            .is_ok()
    }

    #[test]
    fn its_certificates_are_accepted_only_under_localhost() {
        let dir = tempfile::tempdir().unwrap();
        let authority = Authority::load_or_create(&dir.path().join("ca")).unwrap();

        for host in ["feat-x.shop.localhost", "dailies.localhost"] {
            assert!(is_accepted(&authority, host), "{host}");
        }
        for host in [
            "example.com",
            "localhost.example.com",
            "192.0.2.1",
            "2001:db8::1",
        ] {
            assert!(!is_accepted(&authority, host), "{host}");
        }
    }

    #[test]
    fn one_made_without_constraints_is_kept_and_known() {
        let dir = tempfile::tempdir().unwrap();
        let ca = dir.path().join("ca");
        assert!(Authority::load_or_create(&ca).unwrap().is_constrained());
        assert!(Authority::load_or_create(&ca).unwrap().is_constrained());
        let mut old = params();
        old.name_constraints = None;
        let key = KeyPair::generate().unwrap();
        let certificate = old.self_signed(&key).unwrap();
        write_private(&ca.join("ca.key"), &key.serialize_pem()).unwrap();
        write_whole(&ca.join("ca.crt"), &certificate.pem()).unwrap();

        let authority = Authority::load_or_create(&ca).unwrap();

        assert!(!authority.is_constrained());
        assert!(authority.matches(certificate.der()));
        assert!(is_accepted(&authority, "feat-x.shop.localhost"));
    }

    #[test]
    fn loading_it_makes_a_key_others_can_read_its_owners_only() {
        let dir = tempfile::tempdir().unwrap();
        let ca = dir.path().join("ca");
        Authority::load_or_create(&ca).unwrap();
        let key = ca.join("ca.key");
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();

        Authority::load_or_create(&ca).unwrap();

        let mode = fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

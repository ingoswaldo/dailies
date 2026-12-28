//! Trusting the local certificate authority (EN-6), so browsers accept session URLs.

use super::{ApiError, Core};
use crate::platform::{Trust, TrustReport, TrustStore};
use crate::view_models::{CertificateAuthorityView, TrustOutcome, TrustStoreView, TrustView};

impl Core {
    /// Makes the user's browsers trust the certificate authority as a root, unless they
    /// already do: on macOS in the login keychain, which asks for the user's password; on
    /// Linux in the user's NSS databases, with the command that would do it for the whole
    /// system.
    pub async fn trust(&self) -> Result<TrustView, ApiError> {
        let done = self
            .platform
            .trust(&self.host_env, self.certificates.authority())
            .await
            .map_err(|error| {
                ApiError::failed("could not trust the Dailies certificate authority", &error)
            })?;
        Ok(self.trust_view(done))
    }

    /// Undoes [`trust`](Self::trust): deletes the certificate authority from where trusting
    /// put it, if it is there.
    pub async fn untrust(&self) -> Result<TrustView, ApiError> {
        let done = self
            .platform
            .untrust(&self.host_env, self.certificates.authority())
            .await
            .map_err(|error| {
                ApiError::failed(
                    "could not stop trusting the Dailies certificate authority",
                    &error,
                )
            })?;
        Ok(self.trust_view(done))
    }

    /// The certificate authority, and whether the OS trusts it.
    pub async fn certificate_authority(&self) -> Result<CertificateAuthorityView, ApiError> {
        let authority = self.certificates.authority();
        let trusted = self
            .platform
            .is_trusted_root(authority)
            .await
            .map_err(|error| {
                ApiError::failed(
                    "could not check whether macOS trusts the Dailies certificate authority",
                    &error,
                )
            })?;
        Ok(CertificateAuthorityView {
            certificate: authority.certificate_file().to_owned(),
            trusted,
        })
    }

    fn trust_view(&self, report: TrustReport) -> TrustView {
        TrustView {
            certificate: self.certificates.authority().certificate_file().to_owned(),
            outcome: match report.outcome {
                Trust::Trusted => TrustOutcome::Trusted,
                Trust::AlreadyTrusted => TrustOutcome::AlreadyTrusted,
                Trust::Removed => TrustOutcome::Removed,
                Trust::NotTrusted => TrustOutcome::NotTrusted,
            },
            store: match report.store {
                TrustStore::LoginKeychain => TrustStoreView::LoginKeychain,
                TrustStore::NssDatabases(databases) => TrustStoreView::NssDatabases { databases },
            },
            system_command: report.system_command,
            should_replace: !self.certificates.authority().is_constrained(),
        }
    }
}

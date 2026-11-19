//! Trusting the local certificate authority (EN-6), so browsers accept session URLs.

use super::{ApiError, Core};
use crate::proxy::ca::trust::{self, Trust};
use crate::view_models::{CertificateAuthorityView, TrustOutcome, TrustView};

impl Core {
    /// Makes the OS trust the certificate authority as a root, unless it already does: on
    /// macOS in the login keychain, which asks for the user's password; elsewhere it returns
    /// the steps to do by hand.
    pub async fn trust(&self) -> Result<TrustView, ApiError> {
        let done = trust::trust(self.certificates.authority())
            .await
            .map_err(|error| {
                ApiError::failed("could not trust the Dailies certificate authority", &error)
            })?;
        Ok(self.trust_view(done))
    }

    /// Undoes [`trust`](Self::trust): on macOS, deletes the certificate authority and its
    /// trust from the login keychain, if it is trusted; elsewhere it returns the steps.
    pub async fn untrust(&self) -> Result<TrustView, ApiError> {
        let done = trust::untrust(self.certificates.authority())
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
        let trusted = trust::is_trusted_root(authority).await.map_err(|error| {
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

    fn trust_view(&self, done: Trust) -> TrustView {
        TrustView {
            certificate: self.certificates.authority().certificate_file().to_owned(),
            outcome: match done {
                Trust::Trusted => TrustOutcome::Trusted,
                Trust::AlreadyTrusted => TrustOutcome::AlreadyTrusted,
                Trust::Removed => TrustOutcome::Removed,
                Trust::NotTrusted => TrustOutcome::NotTrusted,
                Trust::Manual(steps) => TrustOutcome::Manual { steps },
            },
        }
    }
}

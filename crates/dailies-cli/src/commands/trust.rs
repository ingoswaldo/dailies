//! `dailies trust [--remove]`.

use dailies_core::view_models::{TrustOutcome, TrustView};

use crate::output;

/// `dailies trust`: the OS trusts the certificate authority, or the steps to make it.
pub(crate) fn run(remove: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    let view = if remove {
        client.untrust()?
    } else {
        client.trust()?
    };
    output::line(&message(&view, remove))?;
    Ok(())
}

fn message(view: &TrustView, remove: bool) -> String {
    let certificate = view.certificate.display();
    match &view.outcome {
        TrustOutcome::Trusted => format!(
            "Trusted the Dailies certificate authority in your login keychain, so browsers \
             accept session URLs ({certificate})"
        ),
        TrustOutcome::AlreadyTrusted => {
            format!("The Dailies certificate authority is already trusted ({certificate})")
        }
        TrustOutcome::Removed => format!(
            "Removed the Dailies certificate authority from your login keychain ({certificate})"
        ),
        TrustOutcome::NotTrusted => format!(
            "The Dailies certificate authority isn't trusted or in your login keychain, so \
             there is nothing to remove ({certificate})"
        ),
        TrustOutcome::Manual { steps } => {
            let mut text = if remove {
                format!(
                    "Dailies can't change what this system trusts. To stop trusting \
                     {certificate}:"
                )
            } else {
                format!(
                    "Dailies can't change what this system trusts. To trust {certificate}, \
                     so browsers accept session URLs:"
                )
            };
            for step in steps {
                text.push_str("\n  ");
                text.push_str(step);
            }
            text
        }
    }
}

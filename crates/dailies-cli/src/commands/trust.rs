//! `dailies trust [--remove]`.

use dailies_core::view_models::{TrustOutcome, TrustStoreView, TrustView};

use crate::output;

/// `dailies trust`: the user's browsers trust the certificate authority.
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
    let store = match &view.store {
        TrustStoreView::LoginKeychain => "your login keychain",
        TrustStoreView::NssDatabases { .. } => "your NSS databases",
    };
    let mut text = match &view.outcome {
        TrustOutcome::Trusted => format!(
            "Trusted the Dailies certificate authority in {store}, so browsers accept session \
             URLs ({certificate})"
        ),
        TrustOutcome::AlreadyTrusted => {
            format!("The Dailies certificate authority is already trusted ({certificate})")
        }
        TrustOutcome::Removed => {
            format!("Removed the Dailies certificate authority from {store} ({certificate})")
        }
        TrustOutcome::NotTrusted => format!(
            "The Dailies certificate authority isn't trusted or in {store}, so there is \
             nothing to remove ({certificate})"
        ),
    };
    if let TrustStoreView::NssDatabases { databases } = &view.store {
        for database in databases {
            text.push_str("\n  ");
            text.push_str(&database.display().to_string());
        }
    }
    if let Some(command) = &view.system_command {
        text.push_str(if remove {
            "\nIf you trusted it system-wide too, run:\n  "
        } else {
            "\nTo trust it system-wide too, for tools that don't read these, run:\n  "
        });
        text.push_str(command);
    }
    if view.should_replace {
        text.push_str(&replacing(view, remove));
    }
    text
}

/// How to replace a certificate authority that can vouch for any site.
fn replacing(view: &TrustView, is_removed: bool) -> String {
    let folder = view.certificate.parent().unwrap_or(&view.certificate);
    let first = if is_removed {
        ""
    } else {
        "run `dailies trust --remove`, "
    };
    format!(
        "\nAn older Dailies made this certificate authority, and it can vouch for any site. To \
         replace it with one limited to localhost names: {first}quit Dailies, delete {}, start \
         Dailies again and run `dailies trust`.",
        folder.display()
    )
}

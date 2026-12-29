use serde::{Deserialize, Serialize};

use crate::AccountKind;

/// How the provider authenticates. OAuth2 flows and app-password guidance are wired in M1/M2.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProviderAuth {
    Password,
    AppPassword,
    OAuth2,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    pub id: String,
    pub label: String,
    pub kind: AccountKind,
    pub auth: ProviderAuth,
    pub imap_host: Option<String>,
    pub imap_port: Option<u16>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub caldav_url: Option<String>,
    pub domains: Vec<String>,
    pub notes: String,
    /// True for providers reached through an undocumented API.
    pub experimental: bool,
}

fn s(value: &str) -> String {
    value.to_string()
}

fn strv(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| s(v)).collect()
}

/// Built-in provider presets. The `custom` preset covers any standard IMAP/SMTP server.
pub fn provider_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: s("google"),
            label: s("Google / Gmail"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::OAuth2,
            imap_host: Some(s("imap.gmail.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.gmail.com")),
            smtp_port: Some(465),
            caldav_url: None,
            domains: strv(&["gmail.com", "googlemail.com"]),
            notes: s("Sign in with Google (OAuth2). App passwords work when 2-Step Verification is on. Calendar uses the Google API."),
            experimental: false,
        },
        ProviderPreset {
            id: s("microsoft"),
            label: s("Microsoft Outlook / 365"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::OAuth2,
            imap_host: Some(s("outlook.office365.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp-mail.outlook.com")),
            smtp_port: Some(587),
            caldav_url: None,
            domains: strv(&["outlook.com", "hotmail.com", "live.com", "msn.com", "office365.com"]),
            notes: s("Microsoft disabled password sign-in for personal and work accounts; OAuth2 is required."),
            experimental: false,
        },
        ProviderPreset {
            id: s("proton"),
            label: s("Proton Mail (free plan)"),
            kind: AccountKind::ProtonApi,
            auth: ProviderAuth::Password,
            imap_host: None,
            imap_port: None,
            smtp_host: None,
            smtp_port: None,
            caldav_url: None,
            domains: strv(&["proton.me", "protonmail.com", "pm.me"]),
            notes: s("Uses Proton's undocumented API with end-to-end decryption. Works on free accounts; not affiliated with Proton AG and may break when Proton changes its API."),
            experimental: true,
        },
        ProviderPreset {
            id: s("proton-bridge"),
            label: s("Proton Mail (Bridge, paid plan)"),
            kind: AccountKind::ProtonBridge,
            auth: ProviderAuth::AppPassword,
            imap_host: Some(s("127.0.0.1")),
            imap_port: Some(1143),
            smtp_host: Some(s("127.0.0.1")),
            smtp_port: Some(1025),
            caldav_url: None,
            domains: strv(&["proton.me", "protonmail.com", "pm.me"]),
            notes: s("Connects to Proton Mail Bridge running locally. Clean IMAP/SMTP; requires a paid Proton plan."),
            experimental: false,
        },
        ProviderPreset {
            id: s("jmap"),
            label: s("JMAP server"),
            kind: AccountKind::Jmap,
            auth: ProviderAuth::Password,
            imap_host: None,
            imap_port: None,
            smtp_host: None,
            smtp_port: None,
            caldav_url: None,
            domains: Vec::new(),
            notes: s("Any server that speaks JMAP (RFC 8620/8621): Fastmail, Cyrus, Stalwart, Apache James and others. Enter the session address, for example https://mail.example.com."),
            experimental: false,
        },
        ProviderPreset {
            id: s("icloud"),
            label: s("iCloud Mail"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::AppPassword,
            imap_host: Some(s("imap.mail.me.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.mail.me.com")),
            smtp_port: Some(587),
            caldav_url: Some(s("https://caldav.icloud.com")),
            domains: strv(&["icloud.com", "me.com", "mac.com"]),
            notes: s("Requires an app-specific password generated from an Apple ID."),
            experimental: false,
        },
        ProviderPreset {
            id: s("fastmail"),
            label: s("Fastmail"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::AppPassword,
            imap_host: Some(s("imap.fastmail.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.fastmail.com")),
            smtp_port: Some(465),
            caldav_url: Some(s("https://caldav.fastmail.com")),
            domains: strv(&["fastmail.com", "fastmail.fm"]),
            notes: s("Use an app password with IMAP/SMTP and CalDAV scopes."),
            experimental: false,
        },
        ProviderPreset {
            id: s("yahoo"),
            label: s("Yahoo Mail"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::AppPassword,
            imap_host: Some(s("imap.mail.yahoo.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.mail.yahoo.com")),
            smtp_port: Some(465),
            caldav_url: None,
            domains: strv(&["yahoo.com", "ymail.com", "rocketmail.com"]),
            notes: s("Requires an app password from Yahoo Account Security."),
            experimental: false,
        },
        ProviderPreset {
            id: s("zoho"),
            label: s("Zoho Mail"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::AppPassword,
            imap_host: Some(s("imap.zoho.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.zoho.com")),
            smtp_port: Some(465),
            caldav_url: Some(s("https://calendar.zoho.com")),
            domains: strv(&["zoho.com", "zohomail.com"]),
            notes: s("Personal Zoho accounts use imap.zoho.com; regional data centres use imap.zoho.eu, .in, .com.au, or .jp."),
            experimental: false,
        },
        ProviderPreset {
            id: s("gmx"),
            label: s("GMX"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::Password,
            imap_host: Some(s("imap.gmx.com")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.gmx.com")),
            smtp_port: Some(587),
            caldav_url: None,
            domains: strv(&["gmx.com", "gmx.net", "gmx.de"]),
            notes: s("Enable IMAP and POP3 access in GMX settings first."),
            experimental: false,
        },
        ProviderPreset {
            id: s("mailbox-org"),
            label: s("mailbox.org"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::Password,
            imap_host: Some(s("imap.mailbox.org")),
            imap_port: Some(993),
            smtp_host: Some(s("smtp.mailbox.org")),
            smtp_port: Some(465),
            caldav_url: Some(s("https://dav.mailbox.org")),
            domains: strv(&["mailbox.org"]),
            notes: s("Standard IMAP/SMTP and CalDAV."),
            experimental: false,
        },
        ProviderPreset {
            id: s("posteo"),
            label: s("Posteo"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::Password,
            imap_host: Some(s("posteo.de")),
            imap_port: Some(993),
            smtp_host: Some(s("posteo.de")),
            smtp_port: Some(465),
            caldav_url: Some(s("https://posteo.de:8843")),
            domains: strv(&["posteo.de", "posteo.net"]),
            notes: s("Standard IMAP/SMTP and CalDAV."),
            experimental: false,
        },
        ProviderPreset {
            id: s("custom"),
            label: s("Other (IMAP / SMTP)"),
            kind: AccountKind::Imap,
            auth: ProviderAuth::Password,
            imap_host: None,
            imap_port: None,
            smtp_host: None,
            smtp_port: None,
            caldav_url: None,
            domains: Vec::new(),
            notes: s("Any standard IMAP/SMTP provider. Manual host settings and autodiscovery arrive with mail sync in M1."),
            experimental: false,
        },
    ]
}

pub fn provider_by_id(id: &str) -> Option<ProviderPreset> {
    provider_presets().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_required_providers_and_ids_are_unique() {
        let presets = provider_presets();
        let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
        for required in [
            "google",
            "microsoft",
            "proton",
            "proton-bridge",
            "jmap",
            "custom",
        ] {
            assert!(ids.contains(&required), "missing provider {required}");
        }
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "provider ids must be unique");
    }

    #[test]
    fn standard_providers_have_imap_and_smtp_hosts() {
        for preset in provider_presets() {
            // Proton's API and JMAP reach mail without IMAP or SMTP.
            let is_standard = !matches!(preset.kind, AccountKind::ProtonApi | AccountKind::Jmap);
            if is_standard && preset.id != "custom" {
                assert!(
                    preset.imap_host.is_some() && preset.imap_port.is_some(),
                    "{}",
                    preset.id
                );
                assert!(
                    preset.smtp_host.is_some() && preset.smtp_port.is_some(),
                    "{}",
                    preset.id
                );
            }
        }
    }

    #[test]
    fn provider_lookup_and_flags() {
        assert!(provider_by_id("google").is_some());
        assert!(provider_by_id("does-not-exist").is_none());
        let proton = provider_by_id("proton").unwrap();
        assert_eq!(proton.kind, AccountKind::ProtonApi);
        assert!(proton.experimental);
        assert_eq!(provider_by_id("google").unwrap().auth, ProviderAuth::OAuth2);
    }
}

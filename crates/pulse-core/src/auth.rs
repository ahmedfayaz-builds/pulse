//! OIDC PKCE & RFC 8628 Device Authorization endpoints for Pulse desktop/CLI sync.

pub const AUTH_ISSUER: &str = "https://auth.ahmedfayaz.com";
pub const CLIENT_ID: &str = "pulse-desktop";
pub const AUTHORIZE_ENDPOINT: &str = "https://auth.ahmedfayaz.com/api/auth/oauth2/authorize";
pub const TOKEN_ENDPOINT: &str = "https://auth.ahmedfayaz.com/api/auth/oauth2/token";
pub const DEVICE_AUTH_ENDPOINT: &str = "https://auth.ahmedfayaz.com/api/auth/device/code";
pub const JWKS_ENDPOINT: &str = "https://auth.ahmedfayaz.com/api/auth/jwks";
pub const LOOPBACK_REDIRECT_URI: &str = "http://127.0.0.1/callback";
pub const DEFAULT_SCOPES: &str = "openid profile email offline_access";

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub issuer: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scopes: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            issuer: AUTH_ISSUER.to_string(),
            client_id: CLIENT_ID.to_string(),
            redirect_uri: LOOPBACK_REDIRECT_URI.to_string(),
            scopes: DEFAULT_SCOPES.to_string(),
        }
    }
}

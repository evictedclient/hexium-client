//! Client for the Hexium account backend: sign in, sign up with an invite,
//! and owner invite management. Separate from the hexium.wtf session cookie.

use std::fmt;
use std::sync::RwLock;
use std::time::Duration;

use reqwest::Method;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct Error {
    pub status: u16,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountUser {
    pub id: i64,
    pub username: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub created_at: i64,
}

impl AccountUser {
    pub fn is_owner(&self) -> bool {
        self.role == "owner"
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Auth {
    pub token: String,
    pub user: AccountUser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invite {
    pub id: i64,
    pub code: String,
    pub link: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub used_at: Option<i64>,
    #[serde(default)]
    pub used_by: Option<String>,
    #[serde(default)]
    pub revoked_at: Option<i64>,
}

impl Invite {
    pub fn active(&self) -> bool {
        self.used_at.is_none() && self.revoked_at.is_none()
    }
}

pub struct AccountClient {
    base: String,
    http: reqwest::Client,
    token: RwLock<Option<String>>,
}

impl AccountClient {
    pub fn new(base: &str, token: Option<&str>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .user_agent(format!("{}{}", obfstr::obfstr!("hexium-client/"), env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            base: base.trim_end_matches('/').to_string(),
            http,
            token: RwLock::new(token.map(str::to_string)),
        }
    }

    pub fn set_token(&self, token: Option<&str>) {
        if let Ok(mut stored) = self.token.write() {
            *stored = token.map(str::to_string);
        }
    }

    fn current_token(&self) -> Option<String> {
        self.token.read().ok().and_then(|stored| stored.clone())
    }

    async fn send<T: for<'de> Deserialize<'de>>(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
        with_auth: bool,
    ) -> Result<T, Error> {
        let mut request = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(body) = body {
            request = request.json(&body);
        }
        if with_auth {
            let Some(token) = self.current_token() else {
                return Err(Error {
                    status: 401,
                    message: "Sign in first.".to_string(),
                });
            };
            request = request.bearer_auth(token);
        }
        let response = request.send().await.map_err(|error| Error {
            status: 0,
            message: format!("Could not reach the account server ({error})."),
        })?;
        let status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|error| Error {
            status: 0,
            message: format!("Could not read the account server reply ({error})."),
        })?;
        if status >= 400 {
            let message = serde_json::from_slice::<serde_json::Value>(&bytes)
                .ok()
                .and_then(|value| value.get("error").and_then(|text| text.as_str()).map(str::to_string))
                .unwrap_or_else(|| format!("Account server error ({status})."));
            return Err(Error { status, message });
        }
        serde_json::from_slice(&bytes).map_err(|error| Error {
            status,
            message: format!("Unexpected account server reply ({error})."),
        })
    }

    pub async fn login(&self, username: &str, password: &str) -> Result<Auth, Error> {
        let path = obfstr::obfstr!("/api/auth/login").to_string();
        self.send(
            Method::POST,
            &path,
            Some(serde_json::json!({ "username": username, "password": password })),
            false,
        )
        .await
    }

    pub async fn register(&self, username: &str, password: &str, invite: &str) -> Result<Auth, Error> {
        let path = obfstr::obfstr!("/api/auth/register").to_string();
        self.send(
            Method::POST,
            &path,
            Some(serde_json::json!({
                "username": username,
                "password": password,
                "invite_code": invite
            })),
            false,
        )
        .await
    }

    pub async fn me(&self) -> Result<AccountUser, Error> {
        #[derive(Deserialize)]
        struct Wrapped {
            user: AccountUser,
        }
        let path = obfstr::obfstr!("/api/auth/me").to_string();
        let wrapped: Wrapped = self.send(Method::GET, &path, None, true).await?;
        Ok(wrapped.user)
    }

    pub async fn logout_token(&self, token: &str) {
        let _ = self
            .http
            .post(format!("{}{}", self.base, obfstr::obfstr!("/api/auth/logout")))
            .bearer_auth(token)
            .json(&serde_json::json!({}))
            .send()
            .await;
    }

    pub async fn invites(&self) -> Result<Vec<Invite>, Error> {
        #[derive(Deserialize)]
        struct Wrapped {
            invites: Vec<Invite>,
        }
        let path = obfstr::obfstr!("/api/invites").to_string();
        let wrapped: Wrapped = self.send(Method::GET, &path, None, true).await?;
        Ok(wrapped.invites)
    }

    pub async fn create_invite(&self) -> Result<Invite, Error> {
        #[derive(Deserialize)]
        struct Wrapped {
            invite: Invite,
        }
        let path = obfstr::obfstr!("/api/invites").to_string();
        let wrapped: Wrapped = self
            .send(Method::POST, &path, Some(serde_json::json!({})), true)
            .await?;
        Ok(wrapped.invite)
    }

    pub async fn revoke_invite(&self, id: i64) -> Result<(), Error> {
        let path = format!("{}{id}", obfstr::obfstr!("/api/invites/"));
        let _: serde_json::Value = self
            .send(Method::DELETE, &path, None, true)
            .await?;
        Ok(())
    }
}

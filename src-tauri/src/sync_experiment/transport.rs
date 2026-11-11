//! Emulator-only Firebase adapter. No SDK cache, admin token or production URL.
use super::exchange::{Snapshot, SnapshotTransport};
use crate::db::{
    portable::{self, PortableConversation, MAX_BYTES},
    AppResult,
};
use reqwest::{Client, Response, StatusCode};
use serde_json::{json, Value};
use std::time::Duration;

pub(super) const PROJECT: &str = "demo-chatwright-sync";
pub(super) struct Firebase {
    pub client: Client,
    pub base: String,
    pub uid: String,
    token: String,
}

async fn bounded_json(mut response: Response) -> AppResult<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Emulator response interrupted")?
    {
        if bytes.len() + chunk.len() > MAX_BYTES * 6 + 4096 {
            return Err("Emulator response exceeds limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid emulator JSON".into())
}

impl Firebase {
    pub async fn sign_in(host: &str, identity: &str, offline: bool) -> AppResult<Self> {
        if !matches!(host, "127.0.0.1" | "10.0.2.2") || !matches!(identity, "owner" | "other") {
            return Err(
                "Only fixed emulator endpoints and synthetic test identities are permitted".into(),
            );
        }
        // Disallow environment proxy routing and HTTP redirects: neither can
        // forward a token/payload to an endpoint outside this explicit allow-list.
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Cannot create emulator client")?;
        let port = if offline { 1 } else { 9099 };
        let auth = format!("http://{host}:{port}/identitytoolkit.googleapis.com/v1/accounts");
        let credentials = json!({"email":format!("{identity}@chatwright.invalid"),"password":"synthetic-emulator-only-password","returnSecureToken":true});
        let response = client
            .post(format!("{auth}:signInWithPassword?key=emulator-only"))
            .json(&credentials)
            .send()
            .await
            .map_err(|_| "Authentication emulator unavailable; local changes retained")?;
        let mut status = response.status();
        let mut result = bounded_json(response).await?;
        if status == StatusCode::BAD_REQUEST
            && matches!(
                result["error"]["message"].as_str(),
                Some("EMAIL_NOT_FOUND" | "INVALID_LOGIN_CREDENTIALS")
            )
        {
            let response = client
                .post(format!("{auth}:signUp?key=emulator-only"))
                .json(&credentials)
                .send()
                .await
                .map_err(|_| "Authentication emulator unavailable")?;
            status = response.status();
            result = bounded_json(response).await?;
        }
        if !status.is_success() {
            return Err(format!("Synthetic authentication failed (HTTP {status})"));
        }
        let uid = result["localId"]
            .as_str()
            .ok_or("Missing test identity")?
            .to_owned();
        if uid.is_empty()
            || uid.len() > 128
            || !uid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("Invalid test identity".into());
        }
        let token = result["idToken"]
            .as_str()
            .ok_or("Missing user ID token")?
            .to_owned();
        Ok(Self {
            client,
            base: format!("http://{host}:8080/v1/projects/{PROJECT}/databases/(default)/documents"),
            uid,
            token,
        })
    }

    pub fn document_url(&self, id: &str) -> AppResult<String> {
        portable::validate_id(id)?;
        Ok(format!(
            "{}/users/{}/conversations/{id}",
            self.base, self.uid
        ))
    }

    pub fn authenticated(&self, method: reqwest::Method, url: String) -> reqwest::RequestBuilder {
        self.client.request(method, url).bearer_auth(&self.token)
    }
}

impl SnapshotTransport for Firebase {
    async fn fetch(&self, id: &str) -> AppResult<Option<Snapshot>> {
        let response = self
            .authenticated(reqwest::Method::GET, self.document_url(id)?)
            .send()
            .await
            .map_err(|_| "Firestore emulator unavailable; local changes retained")?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(format!(
                "Firestore read rejected (HTTP {})",
                response.status()
            ));
        }
        let value = bounded_json(response).await?;
        if value["fields"]["version"]["integerValue"].as_str() != Some("2") {
            return Err("Unsupported Firestore envelope version".into());
        }
        let payload = value["fields"]["payload"]["stringValue"]
            .as_str()
            .ok_or("Missing portable payload")?;
        let data = PortableConversation::decode(payload.as_bytes())?;
        if data.id != id {
            return Err("Remote conversation identity does not match namespace".into());
        }
        let revision = value["updateTime"]
            .as_str()
            .ok_or("Missing Firestore revision")?
            .to_owned();
        Ok(Some(Snapshot { data, revision }))
    }

    /// Optimistic precondition prevents two publishers from dropping each other's
    /// additions. False means refetch/merge/retry, never a blind overwrite.
    async fn publish(
        &self,
        data: &PortableConversation,
        revision: Option<&str>,
    ) -> AppResult<bool> {
        data.validate()?;
        portable::validate_id(&data.id)?;
        let request = self.authenticated(reqwest::Method::POST, format!("{}:commit", self.base));
        let precondition = match revision {
            Some(value) => json!({"updateTime": value}),
            None => json!({"exists": false}),
        };
        let name = format!(
            "projects/{PROJECT}/databases/(default)/documents/users/{}/conversations/{}",
            self.uid, data.id
        );
        let response = request
            .json(&json!({"writes":[{"update":{"name":name,"fields":{
                "version":{"integerValue":"2"},
                "payload":{"stringValue":serde_json::to_string(data).map_err(|e|e.to_string())?}
            }},"currentDocument":precondition}]}))
            .send()
            .await
            .map_err(|_| "Firestore write interrupted; retry safely from local SQLite")?;
        match response.status() {
            StatusCode::OK => Ok(true),
            StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED => Ok(false),
            status => {
                // Firestore REST represents FAILED_PRECONDITION as HTTP 400.
                let body = bounded_json(response).await?;
                if status == StatusCode::BAD_REQUEST
                    && body["error"]["status"] == "FAILED_PRECONDITION"
                {
                    Ok(false)
                } else {
                    Err(format!("Firestore write rejected (HTTP {status})"))
                }
            }
        }
    }
}

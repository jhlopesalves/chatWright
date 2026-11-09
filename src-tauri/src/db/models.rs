//! Provider-specific model catalogue persistence.

use crate::db::{with_db, AppResult, Db};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

/// Acquisition format, mirrored by catalogueStale in the frontend. Bump when a
/// provider fetch must run again; missing optional facts do not imply old data.
pub const CATALOGUE_REVISION: u64 = 1;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub provider_id: String,
    pub id: String,
    pub name: String,
    pub context_length: Option<i64>,
    pub prompt_price: Option<String>,
    pub completion_price: Option<String>,
    pub supported_parameters: Vec<String>,
    pub reasoning: Option<serde_json::Value>,
    /// Local documentation knowledge, never a claim made by the Models API.
    pub responses_compatible: Option<bool>,
    pub fetched_at: String,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

fn model_row(row: &Row<'_>) -> rusqlite::Result<Model> {
    let params: String = row.get(6)?;
    let mut metadata: serde_json::Value = row
        .get::<_, Option<String>>(9)?
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    if row.get::<_, bool>(10)? {
        metadata["catalogueCredentialChanged"] = serde_json::json!(true);
    } else {
        metadata
            .as_object_mut()
            .unwrap()
            .remove("catalogueCredentialChanged");
    }
    Ok(Model {
        provider_id: row.get(0)?,
        id: row.get(1)?,
        name: row.get(2)?,
        context_length: row.get(3)?,
        prompt_price: row.get(4)?,
        completion_price: row.get(5)?,
        supported_parameters: serde_json::from_str(&params).unwrap_or_default(),
        fetched_at: row.get(7)?,
        reasoning: row
            .get::<_, Option<String>>(8)?
            .and_then(|text| serde_json::from_str(&text).ok()),
        responses_compatible: None,
        metadata,
    })
}

pub fn list_models(db: &Db) -> AppResult<Vec<Model>> {
    with_db(db, |c| {
        let mut s = c.prepare("SELECT provider_id,id,name,context_length,prompt_price,completion_price,supported_parameters,fetched_at,reasoning,metadata,
            COALESCE((SELECT value FROM settings WHERE key=provider_id || '_catalogue_epoch'),'') !=
            COALESCE((SELECT value FROM settings WHERE key=provider_id || '_catalogue_refreshed_epoch'),'')
            FROM model_cache ORDER BY provider_id,name COLLATE NOCASE")?;
        let rows = s.query_map([], model_row)?.collect();
        rows
    })
}

/// Read a refresh's credential and configuration epoch under the same lock.
/// Neither value is included in catalogue metadata or error messages.
pub fn catalogue_credentials(db: &Db, provider_id: &str) -> AppResult<(String, String)> {
    with_db(db, |c| {
        c.query_row(
            "SELECT COALESCE((SELECT value FROM settings WHERE key=?1),''),
                    COALESCE((SELECT value FROM settings WHERE key=?2),'')",
            params![
                format!("{provider_id}_api_key"),
                format!("{provider_id}_catalogue_epoch")
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
}

#[cfg(test)]
pub fn replace_models(db: &Db, provider_id: &str, models: &[Model]) -> AppResult<()> {
    let (_, epoch) = catalogue_credentials(db, provider_id)?;
    replace_models_for_credentials(db, provider_id, models, &epoch)
}

/// Cache replacement and acknowledgement of the current configuration are
/// atomic. A failed fetch/replacement must leave both the cache and epoch intact.
pub fn replace_models_for_credentials(
    db: &Db,
    provider_id: &str,
    models: &[Model],
    epoch: &str,
) -> AppResult<()> {
    let mut connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let current: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("{provider_id}_catalogue_epoch")],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if current.as_deref().unwrap_or_default() != epoch {
        return Err(
            "Provider credentials changed during refresh. Retry the catalogue refresh.".into(),
        );
    }
    tx.execute(
        "DELETE FROM model_cache WHERE provider_id=?1",
        [provider_id],
    )
    .map_err(|e| e.to_string())?;
    for m in models {
        tx.execute("INSERT INTO model_cache(provider_id,id,name,context_length,prompt_price,completion_price,supported_parameters,fetched_at,reasoning,metadata) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![m.provider_id,m.id,m.name,m.context_length,m.prompt_price,m.completion_price,serde_json::to_string(&m.supported_parameters).unwrap_or_default(),m.fetched_at,m.reasoning.as_ref().map(ToString::to_string),m.metadata.to_string()]).map_err(|e| e.to_string())?;
    }
    tx.execute(
        "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![format!("{provider_id}_catalogue_refreshed_epoch"), epoch],
    ).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{new_id, open};
    use serde_json::json;

    fn model(provider: &str, revision: bool) -> Model {
        Model {
            provider_id: provider.into(),
            id: "fixture/model".into(),
            name: "Synthetic model".into(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec![],
            reasoning: None,
            responses_compatible: None,
            fetched_at: crate::db::now(),
            metadata: if revision {
                json!({"catalogueRevision": CATALOGUE_REVISION})
            } else {
                json!({})
            },
        }
    }

    #[test]
    fn catalogue_revision_survives_reopen_and_failed_replacement_rolls_back() {
        let path = std::env::temp_dir().join(format!("catalogue-revision-{}.sqlite3", new_id()));
        {
            let database = open(&path).unwrap();
            replace_models(&database, "openrouter", &[model("openrouter", false)]).unwrap();
            replace_models(&database, "openai", &[model("openai", true)]).unwrap();
            let duplicate = model("openrouter", true);
            assert!(
                replace_models(&database, "openrouter", &[duplicate.clone(), duplicate]).is_err()
            );
            let cached = list_models(&database).unwrap();
            assert_eq!(cached.len(), 2);
            assert!(cached
                .iter()
                .find(|m| m.provider_id == "openrouter")
                .unwrap()
                .metadata
                .get("catalogueRevision")
                .is_none());
            replace_models(&database, "openrouter", &[model("openrouter", true)]).unwrap();
        }
        let database = open(&path).unwrap();
        for mut cached in list_models(&database).unwrap() {
            assert_eq!(cached.metadata["catalogueRevision"], CATALOGUE_REVISION);
            // Optional facts really are missing. Serving a catalogue overlay must
            // retain the acquired revision for both verified and unknown entries.
            assert!(cached.metadata.get("description").is_none());
            if cached.provider_id == "openai" {
                crate::providers::openai::annotate_model(&mut cached);
            } else {
                crate::providers::openrouter::annotate_model(&mut cached);
            }
            assert_eq!(cached.metadata["catalogueRevision"], CATALOGUE_REVISION);
        }
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    fn save_key(db: &Db, provider: &str, key: Option<&str>) {
        crate::db::save_settings(
            db,
            "Instructions",
            None,
            if provider == "openrouter" { key } else { None },
            if provider == "openai" { key } else { None },
            &crate::web::WebSettings::default(),
        )
        .unwrap();
    }

    fn credential_stale(db: &Db, provider: &str) -> bool {
        let mut cached = list_models(db).unwrap();
        let model = cached
            .iter_mut()
            .find(|model| model.provider_id == provider)
            .unwrap();
        if provider == "openai" {
            crate::providers::openai::annotate_model(model);
        } else {
            crate::providers::openrouter::annotate_model(model);
        }
        model.metadata["catalogueCredentialChanged"] == true
    }

    #[test]
    fn serving_documented_and_unknown_direct_entries_preserves_credential_invalidation() {
        for id in ["gpt-4.1", "unverified-model"] {
            for changed in [false, true] {
                let mut cached = model("openai", true);
                cached.id = id.into();
                cached.metadata["catalogueCredentialChanged"] = json!(changed);
                crate::providers::openai::annotate_model(&mut cached);
                assert_eq!(cached.metadata["catalogueCredentialChanged"], changed);
                assert_eq!(cached.metadata["catalogueRevision"], CATALOGUE_REVISION);
            }
        }
    }

    #[test]
    fn credential_changes_invalidate_only_their_provider_and_survive_restart_and_failure() {
        for provider in ["openrouter", "openai"] {
            let other = if provider == "openrouter" {
                "openai"
            } else {
                "openrouter"
            };
            let path =
                std::env::temp_dir().join(format!("catalogue-credentials-{}.sqlite3", new_id()));
            {
                let database = open(&path).unwrap();
                replace_models(&database, provider, &[model(provider, true)]).unwrap();
                replace_models(&database, other, &[model(other, true)]).unwrap();
                // Initial configuration invalidates even a freshly dated cache.
                save_key(&database, provider, Some("first-secret"));
                assert!(credential_stale(&database, provider));
                assert!(!credential_stale(&database, other));
                let (_, epoch) = catalogue_credentials(&database, provider).unwrap();
                replace_models_for_credentials(
                    &database,
                    provider,
                    &[model(provider, true)],
                    &epoch,
                )
                .unwrap();
                assert!(!credential_stale(&database, provider));
                // None preserves the key; equal trimmed input is not a change.
                for key in [None, Some(" first-secret ")] {
                    save_key(&database, provider, key);
                    assert_eq!(catalogue_credentials(&database, provider).unwrap().1, epoch);
                    assert!(!credential_stale(&database, provider));
                }
                save_key(&database, provider, Some("replacement-secret"));
                assert!(credential_stale(&database, provider));
                assert!(!credential_stale(&database, other));
                let (_, replacement_epoch) = catalogue_credentials(&database, provider).unwrap();
                // Failed acquisition never replaces rows. A persistence failure
                // must likewise keep the cache invalidated and available.
                let duplicate = model(provider, true);
                assert!(replace_models_for_credentials(
                    &database,
                    provider,
                    &[duplicate.clone(), duplicate],
                    &replacement_epoch
                )
                .is_err());
                assert_eq!(list_models(&database).unwrap().len(), 2);
                assert!(credential_stale(&database, provider));
                let metadata = serde_json::to_string(&list_models(&database).unwrap()).unwrap();
                for secret in ["first-secret", "replacement-secret", &replacement_epoch] {
                    assert!(!metadata.contains(secret));
                }
            }
            {
                let database = open(&path).unwrap();
                assert!(credential_stale(&database, provider));
                assert!(!credential_stale(&database, other));
                let (_, epoch) = catalogue_credentials(&database, provider).unwrap();
                replace_models_for_credentials(
                    &database,
                    provider,
                    &[model(provider, true)],
                    &epoch,
                )
                .unwrap();
                assert!(!credential_stale(&database, provider));
                save_key(&database, provider, Some(""));
                assert!(credential_stale(&database, provider));
                assert_eq!(list_models(&database).unwrap().len(), 2);
                let (_, cleared_epoch) = catalogue_credentials(&database, provider).unwrap();
                save_key(&database, provider, Some("  "));
                assert_eq!(
                    catalogue_credentials(&database, provider).unwrap().1,
                    cleared_epoch
                );
            }
            let database = open(&path).unwrap();
            assert!(credential_stale(&database, provider));
            assert_eq!(catalogue_credentials(&database, provider).unwrap().0, "");
            assert!(!credential_stale(&database, other));
            drop(database);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn refresh_started_before_credential_replacement_or_removal_cannot_restore_freshness() {
        let database = crate::db::test_support::memory_database();
        let provider = "openrouter";
        save_key(&database, provider, Some("first-secret"));
        replace_models(&database, provider, &[model(provider, true)]).unwrap();
        let (_, epoch) = catalogue_credentials(&database, provider).unwrap();
        for key in ["replacement-secret", "first-secret", ""] {
            save_key(&database, provider, Some(key));
            let mut stale_result = model(provider, true);
            stale_result.name = "Obsolete refresh".into();
            let error =
                replace_models_for_credentials(&database, provider, &[stale_result], &epoch)
                    .unwrap_err();
            assert!(error.contains("credentials changed"));
            assert!(!error.contains("secret"));
            assert!(credential_stale(&database, provider));
            assert_eq!(list_models(&database).unwrap()[0].name, "Synthetic model");
        }
    }
}

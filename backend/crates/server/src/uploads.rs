//! Turns queued uploads into photos and documents (design §18). Safe if the
//! same job runs twice: only the first one to finish keeps its result.
use crate::worker::Worker;
use api::media;
use domain::ids::TeamId;
use uuid::Uuid;

/// What processing made, ready to be recorded.
enum Made {
    Photo { width: u32, height: u32 },
    Document,
}

impl Worker {
    pub(crate) async fn process_upload(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = payload
            .get("upload_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or("payload has no upload_id")?;
        let pool = &self.pools.write;
        let e = |e: sqlx::Error| e.to_string();
        let Some(u) = db::uploads::queued(pool, id).await.map_err(e)? else {
            return Ok(()); // already done, or given up on
        };

        let (made, key, bytes) = if u.kind == db::uploads::PDF {
            if let Err(why) = media::check_pdf(&u.data) {
                return db::uploads::reject(pool, id, why).await.map_err(e);
            }
            (Made::Document, media::new_pdf_key(), u.data)
        } else {
            let claimed =
                image::ImageFormat::from_mime_type(&u.content_type).ok_or("unknown photo type")?;
            let data = u.data;
            // Slow and memory-hungry, so off the async threads; one at a time
            // because this worker runs jobs one after another.
            let done = tokio::task::spawn_blocking(move || media::process(&data, claimed))
                .await
                .map_err(|e| e.to_string())?;
            match done {
                Ok(p) => (
                    Made::Photo {
                        width: p.width,
                        height: p.height,
                    },
                    media::new_key(),
                    p.jpeg,
                ),
                Err(why) => return db::uploads::reject(pool, id, why).await.map_err(e),
            }
        };

        self.media.save(&key, &bytes).await?;
        let size = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
        let scope = db::admin::Scope {
            league: u.team_id.is_none(),
            team_ids: u.team_id.into_iter().collect(),
            mfa: true,
        };
        let recorded = async {
            let mut tx = db::admin::begin(pool, &scope).await?;
            let result = match made {
                Made::Photo { width, height } => {
                    let team = u.team_id.ok_or(sqlx::Error::RowNotFound)?;
                    let photo = db::admin::NewPhoto {
                        team: TeamId::from_uuid(team),
                        storage_key: &key,
                        width: i32::try_from(width).unwrap_or(0),
                        height: i32::try_from(height).unwrap_or(0),
                        bytes: size,
                        alt_text: &u.label,
                        uploaded_by: u.uploaded_by,
                        game: u.game_id,
                    };
                    db::admin::insert_photo(&mut tx, &photo).await?.uuid()
                }
                Made::Document => {
                    let file = db::uploads::NewFile {
                        id: Uuid::now_v7(),
                        team: u.team_id,
                        title: &u.label,
                        storage_key: &key,
                        bytes: size,
                        by: u.uploaded_by,
                    };
                    db::uploads::add_file(&mut tx, &file).await?;
                    file.id
                }
            };
            if !db::uploads::finish(&mut tx, id, result).await? {
                return Ok::<bool, sqlx::Error>(false); // rolled back
            }
            tx.commit().await?;
            Ok(true)
        }
        .await;
        if !matches!(recorded, Ok(true)) {
            // Don't leave a file nothing points to.
            if let Err(del) = self.media.delete(&key).await {
                tracing::warn!(error = %del, "could not remove unused upload file");
            }
        }
        if recorded.map_err(e)? {
            self.cache.forget_all().await;
        }
        Ok(())
    }
}
